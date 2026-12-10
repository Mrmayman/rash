/// How a sprite's costume is oriented as its direction changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(i32)]
pub enum RotationStyle {
    /// Rotate freely to face the sprite's direction.
    #[default]
    AllAround = 0,
    /// Never rotate; flip horizontally when facing left.
    LeftRight = 1,
    /// Never rotate or flip.
    DontRotate = 2,
}

impl RotationStyle {
    #[must_use]
    pub fn from_i32(value: i32) -> Self {
        match value {
            1 => Self::LeftRight,
            2 => Self::DontRotate,
            _ => Self::AllAround,
        }
    }

    #[must_use]
    pub fn from_scratch_str(value: &str) -> Self {
        match value {
            "left-right" => Self::LeftRight,
            "don't rotate" => Self::DontRotate,
            _ => Self::AllAround,
        }
    }

    #[must_use]
    pub fn to_scratch_str(&self) -> &'static str {
        match self {
            Self::AllAround => "all around",
            Self::LeftRight => "left-right",
            Self::DontRotate => "don't rotate",
        }
    }
}

/// Wraps a direction into Scratch's `[-180, 180]` range.
#[must_use]
pub fn wrap_direction(direction: f32) -> f32 {
    direction - 360.0 * ((direction - 180.0) / 360.0).ceil()
}

#[cfg(test)]
mod tests {
    use super::{RotationStyle, wrap_direction};

    #[test]
    fn direction_wraps_into_range() {
        assert_eq!(wrap_direction(0.0), 0.0);
        assert_eq!(wrap_direction(90.0), 90.0);
        assert_eq!(wrap_direction(180.0), 180.0);
        assert_eq!(wrap_direction(-180.0), 180.0);
        assert_eq!(wrap_direction(181.0), -179.0);
        assert_eq!(wrap_direction(-181.0), 179.0);
        assert_eq!(wrap_direction(360.0), 0.0);
        assert_eq!(wrap_direction(540.0), 180.0);
        assert_eq!(wrap_direction(-540.0), 180.0);
    }

    #[test]
    fn rotation_style_round_trips() {
        for style in [
            RotationStyle::AllAround,
            RotationStyle::LeftRight,
            RotationStyle::DontRotate,
        ] {
            assert_eq!(RotationStyle::from_i32(style as i32), style);
        }
    }

    #[test]
    fn rotation_style_parses_scratch_names() {
        assert_eq!(
            RotationStyle::from_scratch_str("all around"),
            RotationStyle::AllAround
        );
        assert_eq!(
            RotationStyle::from_scratch_str("left-right"),
            RotationStyle::LeftRight
        );
        assert_eq!(
            RotationStyle::from_scratch_str("don't rotate"),
            RotationStyle::DontRotate
        );
        assert_eq!(
            RotationStyle::from_scratch_str("unknown"),
            RotationStyle::AllAround
        );
    }
}
