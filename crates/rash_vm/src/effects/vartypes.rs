use ecow::EcoString;

use crate::{
    Input, Ptr, ScratchObject,
    data_types::{ID_BOOL, ID_NUMBER, ID_STRING},
    effects::{Effects, VariableWrite},
};

pub trait TypeLattice: Copy + Eq + std::fmt::Debug + Default {
    const NUMBER: Self;
    const BOOL: Self;
    const STRING: Self;
    const OBJECT: Self;
    const UNKNOWN: Self;

    fn is_unknown(self) -> bool;
    fn from_var_type(ty: Option<VarType>) -> Self;
    fn merge_ty(self, other: Self) -> Self;
    fn freeze(self) -> VarTypeChecked;
}

#[derive(PartialEq, Eq, Debug, Default, Clone, Copy)]
pub enum VarTypeMaybe {
    #[default]
    Unknown,
    Number,
    Bool,
    String,
    Object,
}

impl TypeLattice for VarTypeMaybe {
    const NUMBER: Self = Self::Number;
    const BOOL: Self = Self::Bool;
    const STRING: Self = Self::String;
    const OBJECT: Self = Self::Object;
    const UNKNOWN: Self = Self::Unknown;

    fn is_unknown(self) -> bool {
        matches!(self, Self::Unknown)
    }

    fn from_var_type(ty: Option<VarType>) -> Self {
        match ty {
            Some(VarType::Number) => Self::Number,
            Some(VarType::Bool) => Self::Bool,
            Some(VarType::String) => Self::String,
            None => Self::Object,
        }
    }

    fn merge_ty(self, other: Self) -> Self {
        if self == other {
            self
        } else if self == Self::Unknown {
            other
        } else if other == Self::Unknown {
            self
        } else {
            Self::Object
        }
    }

    fn freeze(self) -> VarTypeChecked {
        match self {
            Self::Number => VarTypeChecked::Number,
            Self::Bool => VarTypeChecked::Bool,
            Self::String => VarTypeChecked::String,
            Self::Unknown | Self::Object => VarTypeChecked::Object,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CallSiteInfo<T: TypeLattice = VarTypeChecked> {
    pub at_site: Effects<T>,
    pub arguments: Vec<VariableWrite<T>>,
}

impl<T: TypeLattice> CallSiteInfo<T> {
    pub fn merge(&mut self, other: &Self, var_type: &dyn Fn(Ptr) -> VariableWrite<T>) {
        self.at_site.merge(&other.at_site, var_type);

        // This assumes both have same no. of arguments.
        // If Scratch ever gets variadic arguments, something to look out for.
        for (slf, othr) in self.arguments.iter_mut().zip(other.arguments.iter()) {
            *slf = slf.merge(*othr);
        }
    }

    pub fn sequence(&mut self, effects: &Self, var_type: &dyn Fn(Ptr) -> VariableWrite<T>) {
        self.at_site.sequence(&effects.at_site, var_type);
        self.arguments.clone_from(&effects.arguments);
    }

    pub fn freeze(self) -> CallSiteInfo<VarTypeChecked> {
        CallSiteInfo {
            at_site: self.at_site.freeze(),
            arguments: self
                .arguments
                .into_iter()
                .map(VariableWrite::freeze)
                .collect(),
        }
    }
}

#[derive(PartialEq, Eq, Debug, Default, Clone, Copy)]
pub enum VarTypeChecked {
    Number,
    Bool,
    String,
    #[default]
    Object,
}

impl TypeLattice for VarTypeChecked {
    const NUMBER: Self = Self::Number;
    const BOOL: Self = Self::Bool;
    const STRING: Self = Self::String;
    const OBJECT: Self = Self::Object;
    const UNKNOWN: Self = Self::Object;

    fn is_unknown(self) -> bool {
        false
    }

    fn from_var_type(ty: Option<VarType>) -> Self {
        ty.into()
    }

    fn merge_ty(self, other: Self) -> Self {
        self.intersect(other)
    }

    fn freeze(self) -> VarTypeChecked {
        self
    }
}

impl VarTypeChecked {
    pub fn get_id(self) -> Option<i64> {
        match self {
            Self::Number => Some(ID_NUMBER),
            Self::Bool => Some(ID_BOOL),
            Self::String => Some(ID_STRING),
            Self::Object => None,
        }
    }

    /// Intersects two types: equal types stay, otherwise `Object`.
    #[must_use]
    pub fn intersect(self, other: Self) -> Self {
        if self == other { self } else { Self::Object }
    }

    pub fn size_bytes(&self) -> usize {
        match self {
            VarTypeChecked::Number => size_of::<f64>(),
            VarTypeChecked::Bool => size_of::<i64>(),
            VarTypeChecked::String => size_of::<EcoString>(),
            VarTypeChecked::Object => size_of::<ScratchObject>(),
        }
    }

    pub fn default_value(&self) -> Input {
        match self {
            VarTypeChecked::Number => ScratchObject::Number(0.0),
            VarTypeChecked::Bool => ScratchObject::Bool(false),
            VarTypeChecked::String | VarTypeChecked::Object => {
                ScratchObject::String(EcoString::new())
            }
        }
        .into()
    }
}

impl From<VarType> for VarTypeChecked {
    fn from(value: VarType) -> Self {
        match value {
            VarType::Number => Self::Number,
            VarType::Bool => Self::Bool,
            VarType::String => Self::String,
        }
    }
}

impl From<Option<VarType>> for VarTypeChecked {
    fn from(value: Option<VarType>) -> Self {
        match value {
            Some(n) => n.into(),
            None => Self::Object,
        }
    }
}

impl From<VarTypeChecked> for Option<VarType> {
    fn from(val: VarTypeChecked) -> Self {
        Some(match val {
            VarTypeChecked::Number => VarType::Number,
            VarTypeChecked::Bool => VarType::Bool,
            VarTypeChecked::String => VarType::String,
            VarTypeChecked::Object => return None,
        })
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum VarType {
    Number,
    Bool,
    String,
}
