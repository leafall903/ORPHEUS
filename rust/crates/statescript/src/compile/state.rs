//! Compile-time classification for StateScript state node classes.

use orpheus_stu::schema::classes;

/// Strongly-typed classification of a StateScript state node's STU class.
///
/// Unrecognized classes are preserved verbatim as [`Self::Other`] so strict
/// VM diagnostics can report the exact class name without silent fallback.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompiledStateClass {
    LogicalButton,
    ButtonBlock,
    Stack,
    StackAlt,
    Ability,
    MovementMod,
    CameraOrbit,
    CreateEntity,
    Wait,
    ChaseVar,
    BooleanSwitch,
    DeployableServerGate,
    ModifyHealth,
    PlayScript,
    SetVar,
    Other,
}

/// Decode a raw STU class string into a [`CompiledStateClass`] once at compile time.
pub fn compile_state_class(class: &str) -> CompiledStateClass {
    match class {
        "STUStatescriptStateLogicalButton" => CompiledStateClass::LogicalButton,
        classes::STATE_CLASS_E4A30BCF => CompiledStateClass::ButtonBlock,
        "STUStatescriptStateStack" => CompiledStateClass::Stack,
        classes::STATE_CLASS_A97E6999 => CompiledStateClass::StackAlt,
        "STUStatescriptStateAbility" => CompiledStateClass::Ability,
        classes::MOVEMENT_MODIFIER_STATE => CompiledStateClass::MovementMod,
        classes::OWNER_WIRE_BINDING => CompiledStateClass::CameraOrbit,
        "STUStatescriptStateCreateEntity" => CompiledStateClass::CreateEntity,
        "STUStatescriptStateWait" => CompiledStateClass::Wait,
        "STUStatescriptStateChaseVar" => CompiledStateClass::ChaseVar,
        "STUStatescriptStateBooleanSwitch" => CompiledStateClass::BooleanSwitch,
        classes::DEPLOYABLE_SERVER_GATE_STATE => CompiledStateClass::DeployableServerGate,
        "STUStatescriptStateModifyHealth" => CompiledStateClass::ModifyHealth,
        "STUStatescriptActionPlayScript" => CompiledStateClass::PlayScript,
        "STUStatescriptActionSetVar" => CompiledStateClass::SetVar,
        _ => CompiledStateClass::Other,
    }
}
