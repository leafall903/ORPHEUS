//! Data-driven statescript payload layouts and verified runtime projections.
//!
//! Layouts and H0/H1 projections follow ow174/game/script/codecs.py and
//! ow174/game/statescript.py. The prepared runtime supplies the client table.

use std::{
    collections::{BTreeMap, HashMap},
    error::Error,
    fmt, fs, io,
    path::Path,
};

use indexmap::IndexMap;
use serde::Deserialize;

use crate::script_wire::{Value, ValueEncoding, WireError, write_value};
use orpheus_wire::bits::{BitError, BitWriter};

pub type StatePayload = BTreeMap<String, Value>;
pub type LayoutFields<'a> = BTreeMap<&'a str, FieldValue<'a>>;

#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue<'a> {
    Scalar(Value),
    Unsigned(u64),
    Rows(Vec<LayoutFields<'a>>),
}

impl From<Value> for FieldValue<'_> {
    fn from(value: Value) -> Self {
        Self::Scalar(value)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LayoutMode {
    pub owner: bool,
    pub full: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PayloadMode {
    Remote {
        full: bool,
    },
    Owner {
        full: bool,
        frame_time: i64,
        frame_ms: u32,
    },
}

impl PayloadMode {
    fn layout(self) -> LayoutMode {
        match self {
            Self::Remote { full } => LayoutMode { owner: false, full },
            Self::Owner { full, .. } => LayoutMode { owner: true, full },
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PayloadError {
    Bit(BitError),
    Wire(WireError),
    Unverified(String),
    Unsupported(String),
    Field(String),
    Rows {
        field: String,
        expected: usize,
        actual: usize,
    },
    TimeRange,
}

impl fmt::Display for PayloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bit(error) => error.fmt(f),
            Self::Wire(error) => error.fmt(f),
            Self::Unverified(class) => write!(f, "no verified payload layout for {class}"),
            Self::Unsupported(class) => write!(f, "no runtime payload projection for {class}"),
            Self::Field(name) => write!(f, "invalid state payload field {name:?}"),
            Self::Rows {
                field,
                expected,
                actual,
            } => {
                write!(f, "{field:?} needs {expected} records, received {actual}")
            }
            Self::TimeRange => f.write_str("state payload time is outside the supported range"),
        }
    }
}

impl Error for PayloadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Bit(error) => Some(error),
            Self::Wire(error) => Some(error),
            _ => None,
        }
    }
}

impl From<BitError> for PayloadError {
    fn from(error: BitError) -> Self {
        Self::Bit(error)
    }
}

impl From<WireError> for PayloadError {
    fn from(error: WireError) -> Self {
        Self::Wire(error)
    }
}

#[derive(Debug)]
pub struct CodecTable {
    entries: Vec<Codec>,
    index: HashMap<String, usize>,
}

impl CodecTable {
    pub fn load(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::from_json(&fs::read_to_string(path)?)
    }

    pub fn from_json(text: &str) -> io::Result<Self> {
        let raw: RawTable = serde_json::from_str(text)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let mut entries = Vec::with_capacity(raw.classes.len());
        let mut index = HashMap::with_capacity(raw.classes.len() * 3);
        for (hash, row) in raw.classes {
            let ordinal = entries.len();
            for alias in [hash.clone(), row.name.clone(), format!("STU_{hash}")] {
                index.insert(alias, ordinal);
            }
            let family = row.codec.as_deref().and_then(Family::parse);
            entries.push(Codec {
                hash,
                name: row.name,
                codec: row.codec,
                layout: row.layout,
                stec: row.stec,
                status: row.status,
                family,
            });
        }
        Ok(Self { entries, index })
    }

    pub fn codec(&self, class: &str) -> Option<&Codec> {
        self.entries.get(*self.index.get(class)?)
    }

    pub fn classes(&self) -> impl Iterator<Item = &Codec> {
        self.entries.iter()
    }

    /// An unprojected state can only be sent off if its class has no StEC
    /// payload on the off path.
    pub fn sendable(&self, class: &str, active: bool) -> bool {
        self.codec(class).map_or(!active, |codec| {
            codec.projected() || (!active && !codec.stec())
        })
    }
}

#[derive(Debug)]
pub struct Codec {
    pub hash: String,
    pub name: String,
    pub codec: Option<String>,
    layout: Option<Vec<Op>>,
    stec: bool,
    status: String,
    family: Option<Family>,
}

impl Codec {
    pub fn verified(&self) -> bool {
        self.status == "VERIFIED" && self.layout.is_some()
    }

    pub fn empty(&self) -> bool {
        self.layout.as_ref().is_some_and(Vec::is_empty)
    }

    pub fn stec(&self) -> bool {
        self.stec
    }

    pub fn projected(&self) -> bool {
        self.verified() && self.family.is_some()
    }

    pub fn payload(
        &self,
        payload: &StatePayload,
        mode: PayloadMode,
    ) -> Result<BitWriter, PayloadError> {
        self.payload_with_link(payload, mode, |out, _| {
            out.bit(false);
            Ok(())
        })
    }

    pub fn payload_with_link(
        &self,
        payload: &StatePayload,
        mode: PayloadMode,
        link: impl FnMut(&mut BitWriter, Option<&FieldValue<'static>>) -> Result<(), PayloadError>,
    ) -> Result<BitWriter, PayloadError> {
        self.verified_layout()?;
        let family = self
            .family
            .ok_or_else(|| PayloadError::Unsupported(self.name.clone()))?;
        self.encode_layout_with_link(&project(family, payload, mode)?, mode.layout(), link)
    }

    /// Write fields already expressed in the verified layout's names. Missing
    /// fields use the reference writer's zero, null or absent-link defaults.
    pub fn encode_layout(
        &self,
        fields: &LayoutFields<'_>,
        mode: LayoutMode,
    ) -> Result<BitWriter, PayloadError> {
        self.encode_layout_with_link(fields, mode, |out, _| {
            out.bit(false);
            Ok(())
        })
    }

    /// Linked-state references depend on the frame's instance context.
    pub fn encode_layout_with_link<'a>(
        &self,
        fields: &LayoutFields<'a>,
        mode: LayoutMode,
        mut link: impl FnMut(&mut BitWriter, Option<&FieldValue<'a>>) -> Result<(), PayloadError>,
    ) -> Result<BitWriter, PayloadError> {
        let mut out = BitWriter::new();
        write_ops(&mut out, self.verified_layout()?, fields, mode, &mut link)?;
        Ok(out)
    }

    fn verified_layout(&self) -> Result<&[Op], PayloadError> {
        self.layout
            .as_deref()
            .filter(|_| self.status == "VERIFIED")
            .ok_or_else(|| PayloadError::Unverified(self.name.clone()))
    }
}

#[derive(Deserialize)]
struct RawTable {
    classes: IndexMap<String, RawClass>,
}

#[derive(Deserialize)]
struct RawClass {
    name: String,
    codec: Option<String>,
    layout: Option<Vec<Op>>,
    stec: bool,
    status: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Op {
    Bits {
        f: String,
        n: usize,
    },
    F32 {
        f: String,
    },
    #[serde(rename = "w_u16")]
    Wu16 {
        f: String,
    },
    VarB {
        f: String,
    },
    SignedVar {
        f: String,
    },
    EntityId {
        f: String,
    },
    Value {
        f: String,
    },
    Link {
        f: String,
    },
    If {
        c: String,
        #[serde(rename = "then")]
        yes: Vec<Op>,
        #[serde(rename = "else")]
        no: Vec<Op>,
    },
    Repeat {
        f: String,
        count: Count,
        body: Vec<Op>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Count {
    Fixed(usize),
    Field(String),
}

fn invalid_field(name: &str) -> PayloadError {
    PayloadError::Field(name.into())
}

fn value_integer(value: &Value) -> Option<i128> {
    match value {
        Value::Bool(flag) => Some(i128::from(*flag)),
        Value::Integer(number) => Some(i128::from(*number)),
        Value::Entity(entity) => Some(i128::from(*entity)),
        Value::Float(number) if (i128::MIN as f64..-(i128::MIN as f64)).contains(number) => {
            Some(*number as i128)
        }
        _ => None,
    }
}

fn layout_integer(fields: &LayoutFields<'_>, name: &str) -> Result<i128, PayloadError> {
    match fields.get(name) {
        None => Ok(0),
        Some(FieldValue::Unsigned(number)) => Ok(i128::from(*number)),
        Some(FieldValue::Scalar(value)) => value_integer(value).ok_or_else(|| invalid_field(name)),
        Some(FieldValue::Rows(_)) => Err(invalid_field(name)),
    }
}

fn value_float(value: &Value) -> Option<f64> {
    match value {
        Value::Float(value) => Some(*value),
        Value::Integer(value) => Some(*value as f64),
        Value::Bool(value) => Some(f64::from(u8::from(*value))),
        _ => None,
    }
}

fn layout_float(fields: &LayoutFields<'_>, name: &str) -> Result<f32, PayloadError> {
    let value = match fields.get(name) {
        None => 0.0,
        Some(FieldValue::Unsigned(number)) => *number as f64,
        Some(FieldValue::Scalar(value)) => value_float(value).ok_or_else(|| invalid_field(name))?,
        Some(FieldValue::Rows(_)) => return Err(invalid_field(name)),
    };
    let narrow = value as f32;
    if value.is_finite() && !narrow.is_finite() {
        return Err(invalid_field(name));
    }
    Ok(narrow)
}

fn value_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Integer(value) => *value != 0,
        Value::Float(value) => *value != 0.0,
        Value::Entity(value) => *value != 0,
        Value::String(value) => !value.is_empty(),
        Value::Array(value) => !value.is_empty(),
        _ => true,
    }
}

fn layout_truthy(value: Option<&FieldValue<'_>>) -> bool {
    match value {
        None => false,
        Some(FieldValue::Scalar(value)) => value_truthy(value),
        Some(FieldValue::Unsigned(value)) => *value != 0,
        Some(FieldValue::Rows(value)) => !value.is_empty(),
    }
}

fn condition(
    test: &str,
    fields: &LayoutFields<'_>,
    mode: LayoutMode,
) -> Result<bool, PayloadError> {
    Ok(match test {
        "H" => mode.owner,
        "!H" => !mode.owner,
        "full" => mode.full,
        "H&full" => mode.owner && mode.full,
        _ => {
            if let Some(name) = test.strip_prefix("valid:") {
                let entity = layout_integer(fields, name)?;
                entity != 0 && entity & 0x1fff_ffff != 0x1fff_ffff
            } else if let Some(name) = test.strip_prefix('!') {
                !layout_truthy(fields.get(name))
            } else {
                layout_truthy(fields.get(test))
            }
        }
    })
}

type LinkWriter<'fields, 'call> =
    dyn FnMut(&mut BitWriter, Option<&FieldValue<'fields>>) -> Result<(), PayloadError> + 'call;

fn write_ops<'a>(
    out: &mut BitWriter,
    ops: &[Op],
    fields: &LayoutFields<'a>,
    mode: LayoutMode,
    link: &mut LinkWriter<'a, '_>,
) -> Result<(), PayloadError> {
    for op in ops {
        match op {
            Op::Bits { f, n } => {
                let mask = match *n {
                    0..=63 => (1_u64 << *n) - 1,
                    64 => u64::MAX,
                    _ => return Err(invalid_field(f)),
                };
                out.bits(layout_integer(fields, f)? as u64 & mask, *n)?;
            }
            Op::F32 { f } => out.f32(layout_float(fields, f)?),
            Op::Wu16 { f } => {
                out.w_u16(u16::try_from(layout_integer(fields, f)?).map_err(|_| invalid_field(f))?)
            }
            Op::VarB { f } => {
                out.var_b(u32::try_from(layout_integer(fields, f)?).map_err(|_| invalid_field(f))?)
            }
            Op::SignedVar { f } => {
                let value = layout_integer(fields, f)?;
                let absolute = u32::try_from(value.unsigned_abs()).map_err(|_| invalid_field(f))?;
                out.bit(value < 0);
                out.w_var(absolute);
            }
            Op::EntityId { f } => {
                let entity = match fields.get(f.as_str()) {
                    Some(FieldValue::Scalar(Value::Null)) => 0,
                    _ => u32::try_from(layout_integer(fields, f)?).map_err(|_| invalid_field(f))?,
                };
                out.entity_id((entity != 0).then_some(entity));
            }
            Op::Value { f } => {
                let number;
                let value = match fields.get(f.as_str()) {
                    None => &Value::Null,
                    Some(FieldValue::Scalar(value)) => value,
                    Some(FieldValue::Unsigned(value)) if *value <= u64::from(u32::MAX) => {
                        number = Value::Integer(*value as i64);
                        &number
                    }
                    _ => return Err(invalid_field(f)),
                };
                write_value(out, value, ValueEncoding::Compact)?;
            }
            Op::Link { f } => link(out, fields.get(f.as_str()))?,
            Op::If { c, yes, no } => {
                let branch = if condition(c, fields, mode)? { yes } else { no };
                write_ops(out, branch, fields, mode, link)?;
            }
            Op::Repeat { f, count, body } => {
                let count = match count {
                    Count::Fixed(count) => *count,
                    Count::Field(name) => usize::try_from(layout_integer(fields, name)?)
                        .map_err(|_| invalid_field(name))?,
                };
                let rows = match fields.get(f.as_str()) {
                    None | Some(FieldValue::Scalar(Value::Null)) => &[][..],
                    Some(FieldValue::Rows(rows)) => rows.as_slice(),
                    _ => return Err(invalid_field(f)),
                };
                if rows.len() < count {
                    return Err(PayloadError::Rows {
                        field: f.clone(),
                        expected: count,
                        actual: rows.len(),
                    });
                }
                for row in &rows[..count] {
                    write_ops(out, body, row, mode, link)?;
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
enum Family {
    None,
    Switch,
    DelayedSwitch,
    Start,
    Stack,
    Anim,
    Chase,
    Button,
    Ability,
    Targets,
    Volley,
    Subscript,
    Message,
    Send,
    Link,
    Hits,
    Flags13,
    Frames,
    ValueSlot,
    LinkedTarget,
    Counter2,
    Pulser,
    SprayPlacement,
    Blink,
    NoneU8,
    NoneU16,
    FlaggedValue,
    ValueFlag,
    Time16S64,
    TwoVectorsS64,
    Shockwave,
    Bit,
    StackCounter,
}

impl Family {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "none" => Self::None,
            "switch" => Self::Switch,
            "two_bits" => Self::DelayedSwitch,
            "start" => Self::Start,
            "stack" => Self::Stack,
            "stack_counter" => Self::StackCounter,
            "anim" => Self::Anim,
            "chase" => Self::Chase,
            "button" => Self::Button,
            "ability" => Self::Ability,
            "targets" => Self::Targets,
            "volley" => Self::Volley,
            "subscript" => Self::Subscript,
            "message" => Self::Message,
            "send" => Self::Send,
            "link" => Self::Link,
            "hits" => Self::Hits,
            "flags13" => Self::Flags13,
            "frames" => Self::Frames,
            "value_slot" => Self::ValueSlot,
            "linked_target" => Self::LinkedTarget,
            "counter2" => Self::Counter2,
            "pulser" => Self::Pulser,
            "861D9015" => Self::SprayPlacement,
            "blink" => Self::Blink,
            "none+u8" => Self::NoneU8,
            "none+u16" => Self::NoneU16,
            "63B7ADFD" => Self::FlaggedValue,
            "239B1E64" => Self::ValueFlag,
            "time16+s64" => Self::Time16S64,
            "two_vectors+s64" => Self::TwoVectorsS64,
            "shockwave" => Self::Shockwave,
            "bit" => Self::Bit,
            _ => return None,
        })
    }
}

struct Vm<'a>(&'a StatePayload);

impl Vm<'_> {
    fn flag(&self, name: &str) -> bool {
        self.0.get(name).is_some_and(value_truthy)
    }

    fn optional_int(&self, name: &str) -> Result<Option<i64>, PayloadError> {
        match self.0.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value_integer(value)
                .and_then(|number| i64::try_from(number).ok())
                .map(Some)
                .ok_or_else(|| invalid_field(name)),
        }
    }

    fn integer(&self, name: &str, default: i64) -> Result<i64, PayloadError> {
        Ok(self.optional_int(name)?.unwrap_or(default))
    }

    fn float(&self, name: &str, default: f64) -> Result<f64, PayloadError> {
        self.0.get(name).map_or(Ok(default), |value| {
            value_float(value).ok_or_else(|| invalid_field(name))
        })
    }
}

fn project(
    family: Family,
    payload: &StatePayload,
    mode: PayloadMode,
) -> Result<LayoutFields<'static>, PayloadError> {
    let vm = Vm(payload);
    let owner = mode.layout().owner;
    let mut fields = LayoutFields::new();
    match family {
        Family::None | Family::Send | Family::Link => {}
        Family::Switch => {
            fields.insert("current", Value::Bool(vm.flag("current")).into());
        }
        Family::Shockwave => project_shockwave(&mut fields, payload, &vm)?,
        Family::Bit => {
            fields.insert("value", Value::Bool(vm.flag("value")).into());
        }
        Family::Start => {
            // Owner frames store this payload's time relative to the state
            // start (reader C95C40 / C91150); the layout reads it as a signed
            // varint on the owner condition only. Field names follow the
            // extraction variants of this start-parameter class.
            if let PayloadMode::Owner { frame_time, .. } = mode {
                let start = vm.integer("start", frame_time)?;
                let elapsed = frame_time
                    .checked_sub(start)
                    .ok_or(PayloadError::TimeRange)?;
                for name in ["t", "start"] {
                    fields.insert(name, Value::Integer(elapsed).into());
                }
            }
        }
        Family::DelayedSwitch => {
            fields.insert("a", Value::Bool(vm.flag("current")).into());
            fields.insert("b", Value::Bool(vm.flag("undecided")).into());
        }
        Family::Stack if owner => {
            fields.insert("top", Value::Bool(vm.flag("top")).into());
            fields.insert("under", Value::Bool(vm.flag("under")).into());
        }
        Family::StackCounter => {
            if owner {
                fields.insert("top", Value::Bool(vm.flag("top")).into());
                fields.insert("under", Value::Bool(vm.flag("under")).into());
            }
            fields.insert("counter", Value::Integer(vm.integer("counter", 0)?).into());
        }
        Family::Anim => {
            fields.insert(
                "counter",
                Value::Integer(vm.integer("counter", 0)? & 7).into(),
            );
            // The retail animation reader uses the same optional elapsed
            // field in both layouts. An explicit zero resets a previous seek.
            if let Some(time) = vm.optional_int("time")? {
                fields.insert("has_time", Value::Bool(true).into());
                fields.insert("time_set", Value::Bool(time != 0).into());
                fields.insert("time", Value::Integer(time).into());
            }
        }
        Family::Button | Family::Counter2 => {
            fields.insert("counter", Value::Integer(vm.integer("counter", 0)?).into());
        }
        Family::Volley => project_volley(&mut fields, &vm, mode)?,
        Family::Chase => project_chase(&mut fields, &vm, mode)?,
        Family::Ability => project_ability(&mut fields, &vm, mode)?,
        Family::Targets if owner => project_targets(&mut fields, &vm)?,
        Family::Subscript if owner => {
            fields.insert("child", Value::Integer(vm.integer("child", 0)?).into());
        }
        Family::Message => {
            let sender = u32::try_from(vm.integer("sender_entity", 0)?)
                .map_err(|_| invalid_field("sender_entity"))?;
            let valid = crate::script_expr::valid_entity(sender) && sender & 0x8000_0000 != 0;
            fields.insert("has_sender", Value::Bool(valid).into());
            if valid {
                fields.insert("sender_kind", Value::Bool(sender & 0x2000_0000 != 0).into());
                fields.insert(
                    "sender",
                    Value::Integer(i64::from(sender & 0x1fff_ffff)).into(),
                );
            }
            fields.insert("stacked", Value::Bool(vm.flag("stacked")).into());
        }
        Family::Hits => {
            fields.insert("flag", Value::Bool(vm.flag("flag")).into());
        }
        Family::Flags13 => {
            let value = vm.integer("value", 0)?;
            fields.insert("low", Value::Integer(value & 63).into());
            fields.insert("more", Value::Bool(value >> 6 != 0).into());
            fields.insert("high", Value::Integer((value >> 6) & 127).into());
        }
        Family::Stack | Family::Targets | Family::Subscript => {}
        Family::Frames => {
            fields.insert("target", Value::Integer(vm.integer("target", 0)?).into());
        }
        Family::ValueSlot => {
            fields.insert("which", Value::Bool(vm.flag("which")).into());
            fields.insert("value", Value::Integer(vm.integer("value", 0)?).into());
        }
        Family::LinkedTarget => {
            if owner && mode.layout().full {
                fields.insert("values", FieldValue::Rows(vec![LayoutFields::new(); 7]));
            }
        }
        Family::SprayPlacement => project_spray(&mut fields, &vm)?,
        Family::Pulser => {
            fields.insert("fresh", Value::Bool(vm.flag("fresh")).into());
            fields.insert("count", Value::Integer(vm.integer("count", 0)?).into());
        }
        Family::Blink if !owner => {
            fields.insert("value", Value::Integer(vm.integer("value", 0)?).into());
        }
        Family::Blink => {}
        Family::NoneU8 => {
            fields.insert(
                crate::schema::fields::CODEC_FIELD_B4802CE3,
                Value::Integer(vm.integer(crate::schema::fields::CODEC_FIELD_B4802CE3, 0)?).into(),
            );
        }
        Family::NoneU16 => {
            fields.insert(
                crate::schema::fields::CODEC_FIELD_AE2D8911,
                Value::Integer(vm.integer(crate::schema::fields::CODEC_FIELD_AE2D8911, 0)?).into(),
            );
        }
        Family::FlaggedValue => {
            let active = vm.flag("a");
            fields.insert("a", Value::Bool(active).into());
            if active {
                fields.insert("b", Value::Bool(vm.flag("b")).into());
                fields.insert("value", Value::Integer(vm.integer("value", 0)?).into());
            }
        }
        Family::ValueFlag => {
            fields.insert("value", Value::Integer(vm.integer("value", 0)?).into());
            fields.insert("flag", Value::Bool(vm.flag("flag")).into());
        }
        Family::Time16S64 => {
            fields.insert(
                crate::schema::fields::CODEC_FIELD_0007BF47,
                Value::Integer(vm.integer(crate::schema::fields::CODEC_FIELD_0007BF47, 0)?).into(),
            );
            fields.insert("time", Value::Integer(vm.integer("time", 0)?).into());
        }
        Family::TwoVectorsS64 => project_two_vectors_s64(&mut fields, payload, &vm)?,
    }
    Ok(fields)
}

fn project_spray(fields: &mut LayoutFields<'static>, vm: &Vm<'_>) -> Result<(), PayloadError> {
    if vm.0.is_empty() {
        fields.insert("a", Value::Bool(false).into());
        return Ok(());
    }
    let vector = |field| -> Result<[f32; 3], PayloadError> {
        let Some(Value::Vector(value)) = vm.0.get(field) else {
            return Err(invalid_field(field));
        };
        let vector = value.map(|value| value as f32);
        vector
            .iter()
            .all(|part| part.is_finite())
            .then_some(vector)
            .ok_or_else(|| invalid_field(field))
    };
    let angles = |[x, y, z]: [f32; 3]| {
        let yaw = if x == 0.0 && z == 0.0 {
            0.0
        } else {
            f64::from(x).atan2(f64::from(z))
        };
        let pitch = if y.abs() > 0.999_845_5 {
            std::f64::consts::FRAC_PI_2.copysign(f64::from(y))
        } else {
            f64::from(y).asin()
        };
        let quantize = |angle: f64, scale: f32| {
            (32768.0 + (angle as f32 * scale).round()).clamp(0.0, 65535.0) as u32
        };
        [quantize(yaw, 10430.378), quantize(pitch, 20860.756)]
    };
    let [yaw, pitch] = angles(vector("direction")?);
    let point = vector("point")?.map(f32::to_bits);
    let [normal_yaw, normal_pitch] = angles(vector("normal")?);
    fields.insert("a", Value::Bool(true).into());
    for (key, value) in ["v0", "v1", "v2", "v3", "v4", "v5", "v6"].into_iter().zip([
        yaw,
        pitch,
        point[0],
        point[1],
        point[2],
        normal_yaw,
        normal_pitch,
    ]) {
        fields.insert(key, FieldValue::Unsigned(u64::from(value)));
    }
    let entity = match vm.0.get("entity") {
        None => None,
        Some(Value::Entity(entity))
            if entity & 0x8000_0000 != 0
                && entity & 0x1fff_ffff != 0
                && crate::script_expr::valid_entity(*entity) =>
        {
            Some(*entity)
        }
        _ => return Err(invalid_field("entity")),
    };
    let key = match vm.0.get("extra") {
        None => None,
        Some(Value::Integer(key)) if entity.is_some() => Some(
            u32::try_from(*key)
                .ok()
                .filter(|&key| key != 0)
                .ok_or_else(|| invalid_field("extra"))?,
        ),
        _ => return Err(invalid_field("extra")),
    };
    fields.insert("has_entity", Value::Bool(entity.is_some()).into());
    if let Some(entity) = entity {
        fields.insert("entity", Value::Entity(entity).into());
        fields.insert("has_extra", Value::Bool(key.is_some()).into());
        if let Some(key) = key {
            fields.insert("extra", FieldValue::Unsigned(u64::from(key)));
        }
    }
    fields.insert("g", Value::Bool(false).into());
    Ok(())
}

fn project_volley(
    fields: &mut LayoutFields<'static>,
    vm: &Vm<'_>,
    mode: PayloadMode,
) -> Result<(), PayloadError> {
    if let PayloadMode::Owner { frame_time, .. } = mode {
        let start = vm.integer("start", frame_time)?;
        let elapsed = frame_time
            .checked_sub(start)
            .ok_or(PayloadError::TimeRange)?;
        let offset = vm.integer("offset", 0)?;
        fields.insert("t1", Value::Integer(elapsed).into());
        fields.insert("has_offset", Value::Bool(offset != 0).into());
        if offset != 0 {
            fields.insert("offset", Value::Integer(offset).into());
            fields.insert(
                "subindex",
                Value::Integer(vm.integer("subindex", 0)?).into(),
            );
        }
    }
    let volleys = vm.integer("volleys", 1)? & 0xff;
    fields.insert("has_volleys", Value::Bool(volleys != 1).into());
    fields.insert("volleys", Value::Integer(volleys).into());
    fields.insert("counter", Value::Integer(vm.integer("counter", 0)?).into());
    Ok(())
}

fn project_chase(
    fields: &mut LayoutFields<'static>,
    vm: &Vm<'_>,
    mode: PayloadMode,
) -> Result<(), PayloadError> {
    if let Some(Value::Vector([x, y, z])) = vm.0.get("cur") {
        fields.insert("vector", Value::Bool(true).into());
        for (name, part) in [("x", *x), ("y", *y), ("z", *z)] {
            fields.insert(name, Value::Float(part).into());
        }
    } else {
        fields.insert("x", Value::Float(vm.float("cur", 0.0)?).into());
    }
    fields.insert("reached", Value::Bool(vm.flag("reached")).into());
    if let Some(remaining) = vm.optional_int("remaining")? {
        fields.insert("has_remaining", Value::Bool(true).into());
        fields.insert("big", Value::Bool(remaining >= 1 << 16).into());
        fields.insert("remaining", Value::Integer(remaining.max(0)).into());
    }
    if let PayloadMode::Owner {
        frame_time,
        frame_ms,
        ..
    } = mode
    {
        if let Some(last) = vm.optional_int("last")? {
            let t = elapsed(frame_time, frame_ms, last)?;
            if t >= 0 {
                fields.insert("has_last", Value::Bool(true).into());
                fields.insert("t", Value::Integer(t).into());
            }
        }
    }
    Ok(())
}

fn project_ability(
    fields: &mut LayoutFields<'static>,
    vm: &Vm<'_>,
    mode: PayloadMode,
) -> Result<(), PayloadError> {
    fields.insert("flags", Value::Integer(vm.integer("flags", 0)?).into());
    let cur = vm.float("cur", 0.0)?;
    if cur > 0.0 || (mode.layout().owner && cur.is_nan()) {
        let rate = vm.float("rate", 1.0)?;
        fields.insert("has_cur", Value::Bool(true).into());
        fields.insert("cur", Value::Float(cur).into());
        fields.insert("has_rate", Value::Bool(rate != 1.0).into());
        fields.insert("rate", Value::Float(rate).into());
        if let PayloadMode::Owner {
            frame_time,
            frame_ms,
            ..
        } = mode
        {
            if let Some(last) = vm.optional_int("last")? {
                fields.insert(
                    "t",
                    Value::Integer(elapsed(frame_time, frame_ms, last)?.max(0)).into(),
                );
            }
        }
    }
    Ok(())
}

fn project_targets(fields: &mut LayoutFields<'static>, vm: &Vm<'_>) -> Result<(), PayloadError> {
    let targets = match vm.0.get("targets") {
        None => &[][..],
        Some(Value::Array(targets)) => targets.as_slice(),
        _ => return Err(invalid_field("targets")),
    };
    let mut rows = Vec::with_capacity(targets.len());
    for target in targets {
        let Value::Array(pair) = target else {
            return Err(invalid_field("targets"));
        };
        let [entity, age] = pair.as_slice() else {
            return Err(invalid_field("targets"));
        };
        rows.push(LayoutFields::from([
            ("entity", entity.clone().into()),
            ("age", age.clone().into()),
        ]));
    }
    let count = u16::try_from(rows.len()).map_err(|_| invalid_field("targets"))?;
    fields.insert("has_list", Value::Bool(true).into());
    fields.insert("n", Value::Integer(i64::from(count)).into());
    fields.insert("targets", FieldValue::Rows(rows));
    Ok(())
}

fn project_shockwave(
    fields: &mut LayoutFields<'static>,
    payload: &StatePayload,
    vm: &Vm<'_>,
) -> Result<(), PayloadError> {
    let has_list = vm.flag("has_list");
    fields.insert("has_list", Value::Bool(has_list).into());
    if !has_list {
        return Ok(());
    }
    let rows = match payload.get("items") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|entry| {
                let Value::Array(cols) = entry else {
                    return Err(invalid_field("items"));
                };
                if cols.len() != 3 {
                    return Err(invalid_field("items"));
                }
                let a = value_integer(&cols[0])
                    .and_then(|v| i64::try_from(v).ok())
                    .ok_or_else(|| invalid_field("items"))?;
                let b = value_integer(&cols[1])
                    .and_then(|v| i64::try_from(v).ok())
                    .ok_or_else(|| invalid_field("items"))?;
                let c = value_integer(&cols[2])
                    .and_then(|v| i64::try_from(v).ok())
                    .ok_or_else(|| invalid_field("items"))?;
                Ok(LayoutFields::from([
                    ("a", Value::Integer(a).into()),
                    ("b", Value::Integer(b).into()),
                    ("c", Value::Integer(c).into()),
                ]))
            })
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err(invalid_field("items")),
    };
    fields.insert("n", Value::Integer(rows.len() as i64).into());
    fields.insert("items", FieldValue::Rows(rows));
    fields.insert("f", Value::Float(vm.float("f", 0.0)?).into());
    Ok(())
}

fn project_two_vectors_s64(
    fields: &mut LayoutFields<'static>,
    payload: &StatePayload,
    vm: &Vm<'_>,
) -> Result<(), PayloadError> {
    fields.insert(
        crate::schema::fields::CODEC_FIELD_0007BF47,
        Value::Integer(vm.integer(crate::schema::fields::CODEC_FIELD_0007BF47, 0)?).into(),
    );
    fields.insert("a", Value::Bool(vm.flag("a")).into());
    let has_vectors = vm.flag("b");
    fields.insert("b", Value::Bool(has_vectors).into());
    if !has_vectors {
        return Ok(());
    }
    let floats: [f64; 6] = match payload.get("v") {
        None | Some(Value::Null) => match (payload.get("v1"), payload.get("v2")) {
            (Some(Value::Vector(v1)), Some(Value::Vector(v2))) => {
                [v1[0], v1[1], v1[2], v2[0], v2[1], v2[2]]
            }
            (None, None) => [0.0; 6],
            _ => return Err(invalid_field("v")),
        },
        Some(Value::Array(items)) if items.len() == 6 => {
            let mut out = [0.0; 6];
            for (dst, val) in out.iter_mut().zip(items) {
                *dst = value_float(val).ok_or_else(|| invalid_field("v"))?;
            }
            out
        }
        Some(_) => return Err(invalid_field("v")),
    };
    let rows = floats
        .into_iter()
        .map(|x| LayoutFields::from([("x", Value::Float(x).into())]))
        .collect();
    fields.insert("v", FieldValue::Rows(rows));
    Ok(())
}

fn elapsed(frame_time: i64, frame_ms: u32, last: i64) -> Result<i64, PayloadError> {
    frame_time
        .checked_add(i64::from(frame_ms))
        .and_then(|next| next.checked_sub(last))
        .ok_or(PayloadError::TimeRange)
}

#[cfg(test)]
#[path = "script_codecs_tests.rs"]
mod tests;
