use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    io::{Read, Seek},
    path::Path,
};

use json::{Block, JsonBlock, JsonStruct};

use rash_core::{CostumeStore, RotationStyle, SpriteLoadData};
use rash_vm::{
    Input, ListId, Ptr, ScratchBlock, ScratchObject, data_types,
    error::{ErrorConvert, RashError, Trace},
    runtime::{CustomBlockId, ProjectBuilder, SpriteBuilder},
};
use serde_json::Value;
use zip::ZipArchive;

use crate::{
    blocks::{control, op},
    error::ErrExt,
    sprites::{load_blocks, load_costumes},
};
use rash_loader_sb3_json as json;

mod blocks;
mod error;
mod get;
mod helpers;
mod sprites;

pub use error::{FieldType, Sb3Error, Sb3ErrorKind};

pub fn load_from_path(path: impl AsRef<Path>) -> Result<ProjectBuilder, Sb3Error> {
    let path = path.as_ref();
    let file = std::fs::File::open(path)
        .to("std::fs::File::open", "load_from_path")
        .trace(&format!("(path: {})", path.display()))?;
    load_from_reader(file)
}

pub fn load_from_reader<R: Read + Seek>(r: R) -> Result<ProjectBuilder, Sb3Error> {
    let loader = ProjectLoader::new(r)?;
    loader.build()
}

struct ProjectLoader<R: Read + Seek> {
    json: json::JsonStruct,
    archive: ZipArchive<R>,
}

impl<R: Read + Seek> ProjectLoader<R> {
    pub fn new(r: R) -> Result<Self, Sb3Error> {
        const FN_N: &str = "ProjectLoader::new";

        let mut archive = zip::ZipArchive::new(r).to("zip::ZipArchive::new", FN_N)?;

        let json = archive
            .by_name("project.json")
            .to("archive.by_name (project.json)", FN_N)?;
        let json: JsonStruct =
            serde_json::from_reader(json).to("serde_json::from_reader (project.json)", FN_N)?;

        Ok(Self { json, archive })
    }

    pub fn build(mut self) -> Result<ProjectBuilder, Sb3Error> {
        const FN_N: &str = "ProjectLoader::build";

        let mut builder = ProjectBuilder::new();
        let mut costumes = CostumeStore::new();
        let mut variable_map = HashMap::new();
        let mut list_map = HashMap::new();
        let mut state_map = HashMap::new();

        let mut custom_block_num = 0;

        let mut sprite_order = Vec::new();

        for sprite_json in &self.json.targets {
            let id = builder.next_sprite_id();
            let mut sprite = SpriteBuilder::new();

            load_costumes(&mut self.archive, sprite_json, &mut costumes, id).trace(FN_N)?;

            let costume = costumes
                .index_to_id(id, sprite_json.current_costume as usize)
                .unwrap();
            let state = SpriteLoadData {
                x: sprite_json.x.unwrap_or_default(),
                y: sprite_json.y.unwrap_or_default(),
                size: sprite_json.size.unwrap_or(100.0),
                costume,
                shown: sprite_json.visible.unwrap_or(true),
                direction: sprite_json.direction.unwrap_or(90.0),
                rotation_style: sprite_json
                    .rotation_style
                    .as_deref()
                    .map_or(RotationStyle::AllAround, RotationStyle::from_scratch_str),
            };

            state_map.insert(id, state);

            load_blocks(
                sprite_json,
                &mut variable_map,
                &mut list_map,
                &mut custom_block_num,
                &mut sprite,
            )?;

            sprite_order.push((id, sprite_json.layer_order));
            builder.add_sprite(sprite);
        }

        self.load_original_var_values(&mut builder, &variable_map, &list_map);
        // TODO: self.load_original_list_values(&mut builder, &list_map);

        sprite_order.sort_by_key(|(_, order)| *order);
        let sprite_order = sprite_order.into_iter().map(|(id, _)| id).collect();
        builder.set_sprite_order(sprite_order);

        builder.set_costumes(costumes);
        builder.set_init_state(state_map);

        Ok(builder)
    }

    fn load_original_var_values(
        &self,
        builder: &mut ProjectBuilder,
        variable_map: &HashMap<String, Ptr>,
        list_map: &HashMap<String, ListId>,
    ) {
        for sprite in &self.json.targets {
            if sprite.is_stage {
                builder
                    .original_values
                    .extend(sprite.variables.iter().filter_map(|(k, v)| {
                        let p = variable_map.get(k)?;
                        let val = get_value(v.get(1)?)?;
                        Some((*p, val))
                    }));
                builder
                    .original_lists
                    .extend(sprite.lists.iter().filter_map(|(k, (_, v))| {
                        let p = list_map.get(k)?;
                        let vals = v.iter().map(get_value).collect::<Option<Vec<_>>>()?;
                        Some((*p, vals))
                    }));
            } else {
                // TODO: local variables
            }
        }
    }
}

fn get_value(val: &Value) -> Option<ScratchObject> {
    Some(match val {
        Value::Bool(b) => ScratchObject::Bool(*b),
        Value::Number(number) => ScratchObject::Number(number.as_f64()?),
        Value::String(s) => {
            let num = data_types::string_to_number(s);
            if data_types::number_to_string(num).as_str() == s {
                ScratchObject::Number(num)
            } else {
                ScratchObject::String(s.into())
            }
        }
        _ => return None,
    })
}

#[derive(Debug, Clone)]
struct CustomBlockDef {
    args: Vec<String>,
    args_name_to_id: Option<HashMap<String, String>>,
    is_screen_refresh: bool,
    id: CustomBlockId,
}

struct CompileContext<'a> {
    sprite_json: json::Target,
    variable_map: &'a mut HashMap<String, Ptr>,
    list_map: &'a mut HashMap<String, ListId>,

    custom_block_defs: HashMap<String, CustomBlockDef>,
    custom_block_num: &'a mut usize,
    custom_block_defined: HashSet<CustomBlockId>,
    custom_block_used: HashMap<CustomBlockId, usize>,

    current_custom_block: Option<String>,
}

impl CompileContext<'_> {
    fn get_var(&mut self, variable: &str) -> Ptr {
        if let Some(ptr) = self.variable_map.get(variable) {
            *ptr
        } else {
            let ptr = Ptr(self.variable_map.len());
            self.variable_map.insert(variable.to_owned(), ptr);
            ptr
        }
    }

    fn get_list(&mut self, list: &str) -> ListId {
        if let Some(ptr) = self.list_map.get(list) {
            *ptr
        } else {
            let ptr = ListId(self.list_map.len());
            self.list_map.insert(list.to_owned(), ptr);
            ptr
        }
    }

    fn get_block(&self, id: &str) -> Option<&JsonBlock> {
        self.sprite_json.blocks.get(id)
    }

    fn get_custom_block(&mut self, block: &Block) -> Result<CustomBlockDef, Sb3Error> {
        const FN_N: &str = "CompileContext::get_custom_block";

        let block_mutation = block
            .mutation
            .as_ref()
            .ok_or(RashError::field_not_found("self.mutation"))
            .trace(FN_N)?;

        let proccode = block_mutation
            .proccode
            .as_ref()
            .ok_or(RashError::field_not_found("self.mutation.proccode"))
            .trace(FN_N)?;
        let argumentids = block_mutation
            .argumentids
            .as_ref()
            .ok_or(RashError::field_not_found("self.mutation.argumentids"))
            .trace(FN_N)?;

        if let Some(def) = self.custom_block_defs.get_mut(proccode) {
            if def.args_name_to_id.is_none() {
                let args: Vec<String> = serde_json::from_str(argumentids)
                    .to("serde_json::from_str(self.mutation)", FN_N)?;
                if let Some(names) = &block_mutation.argumentnames {
                    def.args_name_to_id = Some(build_argument_names(&args, names)?);
                }
            }
            Ok(def.clone())
        } else {
            let args: Vec<String> = serde_json::from_str(argumentids)
                .to("serde_json::from_str(self.mutation)", FN_N)?;
            let args_name_to_id = if let Some(names) = &block_mutation.argumentnames {
                Some(build_argument_names(&args, names)?)
            } else {
                None
            };

            let warp = block_mutation
                .warp
                .as_ref()
                .ok_or(RashError::field_not_found("self.mutation.warp"))
                .trace(FN_N)?;
            let warp = if warp == "true" {
                true
            } else if warp == "false" {
                false
            } else {
                return Err(RashError::invalid_warp_kind(warp));
            };
            let blockdef = CustomBlockDef {
                args,
                args_name_to_id,
                is_screen_refresh: !warp,
                id: CustomBlockId(*self.custom_block_num),
            };
            *self.custom_block_num += 1;
            self.custom_block_defs
                .insert(proccode.clone(), blockdef.clone());
            Ok(blockdef)
        }
    }
}

fn build_argument_names(args: &[String], names: &str) -> Result<HashMap<String, String>, Sb3Error> {
    const FN_N: &str = "build_argument_names";

    let arg_names: Vec<String> =
        serde_json::from_str(names).to("serde_json::from_str(self.mutation)", FN_N)?;
    let collect = args
        .iter()
        .zip(arg_names)
        .map(|(a, b)| (b, a.clone()))
        .collect();
    Ok(collect)
}

fn load_block(b: &Block, ctx: &mut CompileContext) -> Result<ScratchBlock, Sb3Error> {
    match b.opcode.as_str() {
        "data_setvariableto" => {
            // b.fields.VARIABLE[1]
            let variable_id = get::variable_field(b)?;
            let variable_ptr = ctx.get_var(variable_id);

            let value = get::object(b, ctx, "VALUE").trace("Block::compile.data_setvariableto")?;

            Ok(ScratchBlock::VarSet(variable_ptr, value))
        }
        "operator_add" => op::add(b, ctx),
        "operator_subtract" => op::subtract(b, ctx),
        "operator_multiply" => op::multiply(b, ctx),
        "operator_divide" => op::divide(b, ctx),
        "operator_random" => op::random(b, ctx),
        "operator_join" => op::str_join(b, ctx),
        "operator_letter_of" => op::str_letter_of(b, ctx),
        "operator_contains" => op::str_contains(b, ctx),
        "operator_length" => op::str_length(b, ctx),
        "operator_mod" => op::modulo(b, ctx),
        "operator_round" => op::round(b, ctx),
        "operator_gt" => op::cmp(b, ctx, Ordering::Greater),
        "operator_lt" => op::cmp(b, ctx, Ordering::Less),
        "operator_equals" => op::cmp(b, ctx, Ordering::Equal),
        "operator_and" => Ok(op::and(b, ctx)),
        "operator_or" => Ok(op::or(b, ctx)),
        "operator_not" => op::not(b, ctx),
        "operator_mathop" => op::mathop(b, ctx),
        "data_changevariableby" => {
            let variable = get::variable_field(b)?;
            let value =
                get::object(b, ctx, "VALUE").trace("Block::compile.data_changevariableby")?;
            Ok(ScratchBlock::VarChange(ctx.get_var(variable), value))
        }
        "motion_gotoxy" => {
            let x = get::object(b, ctx, "X").trace("Block::compile.motion_gotoxy")?;
            let y = get::object(b, ctx, "Y").trace("Block::compile.motion_gotoxy")?;

            Ok(ScratchBlock::MotionGoToXY(x, y))
        }
        "motion_setx" => {
            let n = get::object(b, ctx, "X").trace("Block::compile.motion_setx")?;
            Ok(ScratchBlock::MotionSetX(n))
        }
        "motion_sety" => {
            let n = get::object(b, ctx, "Y").trace("Block::compile.motion_sety")?;
            Ok(ScratchBlock::MotionSetY(n))
        }
        "motion_changexby" => {
            let val = get::object(b, ctx, "DX").trace("Block::compile.motion_changexby")?;
            Ok(ScratchBlock::MotionChangeX(val))
        }
        "motion_changeyby" => {
            let val = get::object(b, ctx, "DY").trace("Block::compile.motion_changeyby")?;
            Ok(ScratchBlock::MotionChangeY(val))
        }
        "motion_xposition" => Ok(ScratchBlock::MotionGetX),
        "motion_yposition" => Ok(ScratchBlock::MotionGetY),
        "motion_setrotationstyle" => {
            let style = b
                .fields
                .style
                .as_ref()
                .ok_or(RashError::field_not_found("self.fields.style"))
                .trace("Block::compile.motion_setrotationstyle")?;
            let style = RotationStyle::from_scratch_str(&style.0);
            Ok(ScratchBlock::MotionSetRotationStyle(style))
        }
        "motion_pointindirection" => {
            let direction =
                get::object(b, ctx, "DIRECTION").trace("Block::compile.motion_pointindirection")?;
            Ok(ScratchBlock::MotionSetDirection(direction))
        }
        "motion_turnright" => {
            let direction =
                get::object(b, ctx, "DEGREES").trace("Block::compile.motion_turnright")?;
            Ok(ScratchBlock::MotionTurnCw(direction))
        }
        "motion_turnleft" => {
            let direction =
                get::object(b, ctx, "DEGREES").trace("Block::compile.motion_turnleft")?;
            Ok(ScratchBlock::MotionTurnCcw(direction))
        }
        "motion_movesteps" => {
            let steps = get::object(b, ctx, "STEPS").trace("Block::compile.motion_movesteps")?;
            Ok(ScratchBlock::MotionMoveSteps(steps))
        }
        "motion_direction" => Ok(ScratchBlock::MotionGetDirection),
        "looks_show" => Ok(ScratchBlock::LooksSetShown(true)),
        "looks_hide" => Ok(ScratchBlock::LooksSetShown(false)),
        "control_if" => control::c_if(b, ctx),
        "control_if_else" => control::c_if_else(b, ctx),
        "control_repeat" => control::repeat(b, ctx),
        "control_repeat_until" => control::repeat_until(b, ctx),
        "control_forever" => control::forever(b, ctx),
        "control_stop" => control::stop(b),
        "control_wait_until" => get::object(b, ctx, "CONDITION")
            .trace("Block::compile.control_wait_until")
            .map(ScratchBlock::ControlWaitUntil),
        "looks_say" => {
            // TODO: implement this properly
            let message = get::string(b, ctx, "MESSAGE").trace("Block::compile.looks_say")?;
            Ok(ScratchBlock::LogPrint(message))
        }
        "sensing_dayssince2000" => Ok(ScratchBlock::SensingDaysSince2000),
        "sensing_mousedown" => Ok(ScratchBlock::SensingMouseDown),
        "sensing_mousex" => Ok(ScratchBlock::SensingMouseX),
        "sensing_mousey" => Ok(ScratchBlock::SensingMouseY),
        "procedures_call" => {
            let block = ctx.get_custom_block(b)?;
            ctx.custom_block_used.insert(block.id, block.args.len());

            let args: Result<Vec<Input>, Sb3Error> = block
                .args
                .iter()
                .map(|n| get::object(b, ctx, n).trace("Block::compile.procedures_call"))
                .collect();
            let args = args?;

            Ok(if block.is_screen_refresh {
                ScratchBlock::FunctionCallScreenRefresh(block.id, args)
            } else {
                ScratchBlock::FunctionCallNoScreenRefresh(block.id, args)
            })
        }
        "argument_reporter_string_number" => blocks::argument_reporter(b, ctx),
        "data_deletealloflist" => {
            let list_id = get::list_field(b)?;
            let list_id = ctx.get_list(list_id);
            Ok(ScratchBlock::ListClear(list_id))
        }
        "data_addtolist" => {
            let list_id = get::list_field(b)?;
            let list_id = ctx.get_list(list_id);
            let obj = get::object(b, ctx, "ITEM").trace("Block::compile.data_addtolist")?;
            Ok(ScratchBlock::ListPush(list_id, obj))
        }
        "data_itemnumoflist" => {
            let list_id = get::list_field(b)?;
            let list_id = ctx.get_list(list_id);
            let obj = get::object(b, ctx, "ITEM").trace("Block::compile.data_itemnumoflist")?;
            Ok(ScratchBlock::ListIndexOf(list_id, obj))
        }
        "data_listcontainsitem" => {
            let list_id = get::list_field(b)?;
            let list_id = ctx.get_list(list_id);
            let obj = get::object(b, ctx, "ITEM").trace("Block::compile.data_itemnumoflist")?;
            Ok(ScratchBlock::ListContains(list_id, obj))
        }
        "data_lengthoflist" => {
            let list_id = get::list_field(b)?;
            let list_id = ctx.get_list(list_id);
            Ok(ScratchBlock::ListLength(list_id))
        }
        "data_itemoflist" => {
            let list = get::list_field(b)?;
            let list_id = ctx.get_list(list);
            let index = get::object(b, ctx, "INDEX").trace("Block::compile.data_itemoflist")?;
            Ok(ScratchBlock::ListRead(list_id, index))
        }
        _ => {
            println!("Unknown opcode: {}\n{b:#?}\n", b.opcode);
            Ok(ScratchBlock::OpAdd(0.0.into(), 0.0.into()))
        }
    }
}
