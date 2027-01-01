//! Compile-time classification for StateScript ConfigVar / expression classes.

use orpheus_stu::schema::classes;

/// Strongly-typed classification of common STU ConfigVar classes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompiledConfigVarKind {
    Vec3,
    RandomFloat,
    Expression,
    FixedRandomIndex,
    FixedRandomInt,
    AssetB70476F3,
    Dynamic,
    Bool,
    Int,
    Float,
    Identifier,
    Other,
}

/// Classify a ConfigVar STU `$` class tag into a [`CompiledConfigVarKind`].
pub fn classify_config_var(class: &str) -> CompiledConfigVarKind {
    match class {
        "STUConfigVarVec3" => CompiledConfigVarKind::Vec3,
        classes::EXPR_CLASS_BE0BD267 => CompiledConfigVarKind::RandomFloat,
        classes::DEPLOYABLE_HEALTH_DESC | "STUConfigVarExpression" => {
            CompiledConfigVarKind::Expression
        }
        classes::EXPR_CLASS_CBF6FF14 => CompiledConfigVarKind::FixedRandomIndex,
        classes::EXPR_CLASS_4EC41E8A => CompiledConfigVarKind::FixedRandomInt,
        classes::EXPR_CLASS_B70476F3 => CompiledConfigVarKind::AssetB70476F3,
        "STUConfigVarDynamic" => CompiledConfigVarKind::Dynamic,
        "STUConfigVarBool" => CompiledConfigVarKind::Bool,
        "STUConfigVarInt" => CompiledConfigVarKind::Int,
        "STUConfigVarFloat" => CompiledConfigVarKind::Float,
        "STUConfigVarIdentifier" => CompiledConfigVarKind::Identifier,
        _ => CompiledConfigVarKind::Other,
    }
}
