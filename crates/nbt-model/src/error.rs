use crate::{NodeText, TagType, TagValue};
use nbt_format::{
    numfmt::{parse_f32_checked, parse_f64_checked, FloatParseError},
    NbtError,
};
use nbt_text::{I18n, Key};
use std::{error::Error, fmt, io, path::PathBuf};

#[derive(Debug)]
pub enum StoreError {
    ReadFile { path: PathBuf, source: NbtError },
    NoFileRoot(PathBuf),
    ReadChunk { x: i32, z: i32, source: NbtError },
    NoChunkRoot { x: i32, z: i32 },
    EmptyChunk { x: i32, z: i32 },
    InvalidRegion { cubic: bool, source: NbtError },
    Directory { path: PathBuf, source: io::Error },
    Save { path: PathBuf, source: NbtError },
    Unloaded(NodeText),
}
impl StoreError {
    pub fn render(&self, i18n: I18n) -> String {
        match self {
            Self::ReadFile { path, source } => {
                i18n.format(Key::ReadFile, &[&path.display(), &source.render(i18n)])
            }
            Self::NoFileRoot(path) => i18n.format(Key::NoFileRoot, &[&path.display()]),
            Self::ReadChunk { x, z, source } => {
                i18n.format(Key::ReadChunk, &[x, z, &source.render(i18n)])
            }
            Self::NoChunkRoot { x, z } => i18n.format(Key::NoChunkRoot, &[x, z]),
            Self::EmptyChunk { x, z } => i18n.format(Key::EmptyChunk, &[x, z]),
            Self::InvalidRegion { cubic, .. } => i18n
                .text(if *cubic {
                    Key::InvalidCubicRegion
                } else {
                    Key::InvalidRegion
                })
                .into(),
            Self::Directory { path, source } => {
                i18n.format(Key::ReadDirectory, &[&path.display(), source])
            }
            Self::Save { path, source } => {
                i18n.format(Key::SaveFile, &[&path.display(), &source.render(i18n)])
            }
            Self::Unloaded(node) => i18n.format(Key::SaveUnloaded, &[&node.render(i18n)]),
        }
    }
}
impl Error for StoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ReadFile { source, .. }
            | Self::ReadChunk { source, .. }
            | Self::InvalidRegion { source, .. }
            | Self::Save { source, .. } => Some(source),
            Self::Directory { source, .. } => Some(source),
            _ => None,
        }
    }
}
impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.render(I18n::default()))
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum EditError {
    CannotCreate,
    TagNameRequired,
    NotCompound,
    NotList,
    NotContainer,
    CannotAppend,
    NameRequired,
    DuplicateName,
    InvalidSize,
    InvalidValueFormat,
    ValueOutOfRange,
    RuleMissingName,
    RuleMissingNameOrValue,
    ExistingName(String),
}
impl EditError {
    pub fn render(&self, i18n: I18n) -> String {
        let key = match self {
            Self::CannotCreate => Key::CannotCreate,
            Self::TagNameRequired => Key::TagNameRequired,
            Self::NotCompound => Key::NotCompound,
            Self::NotList => Key::NotList,
            Self::NotContainer => Key::NotContainer,
            Self::CannotAppend => Key::CannotAppend,
            Self::NameRequired => Key::NameRequired,
            Self::DuplicateName => Key::DuplicateName,
            Self::InvalidSize => Key::InvalidSize,
            Self::InvalidValueFormat => Key::InvalidValueFormat,
            Self::ValueOutOfRange => Key::ValueOutOfRange,
            Self::RuleMissingName => Key::RuleMissingName,
            Self::RuleMissingNameOrValue => Key::RuleMissingNameOrValue,
            Self::ExistingName(name) => return i18n.format(Key::ExistingName, &[name]),
        };
        i18n.text(key).into()
    }
}
impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.render(I18n::default()))
    }
}
impl Error for EditError {}
impl From<std::num::ParseIntError> for EditError {
    fn from(error: std::num::ParseIntError) -> Self {
        use std::num::IntErrorKind;
        match error.kind() {
            IntErrorKind::PosOverflow | IntErrorKind::NegOverflow => Self::ValueOutOfRange,
            _ => Self::InvalidValueFormat,
        }
    }
}
impl From<FloatParseError> for EditError {
    fn from(error: FloatParseError) -> Self {
        match error {
            FloatParseError::Overflow => Self::ValueOutOfRange,
            FloatParseError::Format => Self::InvalidValueFormat,
        }
    }
}
pub fn parse_edit_value(kind: TagType, input: &str) -> Result<TagValue, EditError> {
    let text = input.trim();
    Ok(match kind {
        TagType::Byte => TagValue::Byte(text.parse::<i8>()? as u8),
        TagType::Short => TagValue::Short(text.parse()?),
        TagType::Int => TagValue::Int(text.parse()?),
        TagType::Long => TagValue::Long(text.parse()?),
        TagType::Float => TagValue::Float(parse_f32_checked(text)?),
        TagType::Double => TagValue::Double(parse_f64_checked(text)?),
        TagType::String => TagValue::String(input.into()),
        _ => return Err(EditError::InvalidValueFormat),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbt_text::Lang;

    #[test]
    fn numeric_edit_errors_distinguish_overflow_and_format() {
        for (kind, text, error) in [
            (TagType::Byte, "128", EditError::ValueOutOfRange),
            (TagType::Short, "-32769", EditError::ValueOutOfRange),
            (TagType::Int, "abc", EditError::InvalidValueFormat),
            (TagType::Float, "1e99", EditError::ValueOutOfRange),
        ] {
            assert_eq!(parse_edit_value(kind, text).err(), Some(error));
        }
    }

    #[test]
    fn nested_diagnostics_keep_user_data_opaque() {
        let zh = I18n::new(Lang::ZhCn);
        let error = StoreError::ReadFile {
            path: "{1}.nbt".into(),
            source: NbtError::InvalidType(42),
        };
        assert_eq!(
            error.render(zh),
            "无法读取 NBT 文件 {1}.nbt：读取错误：无效的值类型 (42)"
        );
        assert_eq!(
            EditError::ExistingName("{0}".into()).render(zh),
            "已存在名为“{0}”的标签"
        );
    }
}
