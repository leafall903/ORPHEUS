//! Semantic names for reverse-engineered `m_XXXXXXXX` field identifiers.
//!
//! Grouped by domain: weapons/projectiles/knockback/spread, deployables/mines/targeting,
//! native queries/entity filters, and presentation/mode/scene/wire.

// --- Weapons, projectiles, spread, hitscan & knockback ---

/// Hitscan / projectile damage-tag array on `m_modifyHealth`.
pub const MODIFY_HEALTH_DAMAGE_TAGS: &str = "m_148F3152";
/// Asset GUID field inside a damage-tag entry.
pub const DAMAGE_TAG_ASSET: &str = "m_EE3055BD";
/// Literal config-var value modifier / seed override field.
pub const CONFIG_VAR_MODIFIER: &str = "m_EE729DCB";
/// Direct hit damage config block on a volley/hitscan node.
pub const VOLLEY_DIRECT_HIT: &str = "m_6396149F";
/// Blast / splash damage config block on a volley node.
pub const VOLLEY_BLAST_HIT: &str = "m_D2D11CE9";
/// Launch pattern config block on a volley/hitscan node.
pub const VOLLEY_LAUNCH_PATTERN: &str = "m_5EC1EB38";
/// Impact-spawn config block on a volley node.
pub const VOLLEY_IMPACT_SPAWN: &str = "m_49CBA3BC";
/// On-spawn graph reference inside a volley impact-spawn config.
pub const IMPACT_SPAWN_GRAPH: &str = "m_410BF8BD";
/// Projectile impact-spawn lifetime / secondary option field.
pub const IMPACT_SPAWN_OPTIONS: &str = "m_45271E8C";
/// Explicit automatic/semi-auto fire-mode flag on a volley node.
pub const VOLLEY_EXPLICIT_BURST_FLAG: &str = "m_5E4A4E85";
/// Burst/pellet count threshold field on a volley node.
pub const VOLLEY_BURST_COUNT: &str = "m_A17BE89B";
/// Post-bounce fuse duration on a rebounding projectile volley.
pub const VOLLEY_POST_BOUNCE_FUSE: &str = "m_B752FBAE";
/// Expiry transition block on a projectile volley.
pub const VOLLEY_EXPIRY_TRANSITION: &str = "m_747ECB51";
/// Expiry profile boolean flag literal.
pub const EXPIRY_ENABLED_FLAG: &str = "m_756187FA";
/// Expiry profile first frame count literal (180 in 104319).
pub const EXPIRY_FRAMES_A: &str = "m_0E10C877";
/// Expiry profile second frame count literal (180 in 104319).
pub const EXPIRY_FRAMES_B: &str = "m_774BACB7";
/// Weapon reach / range expression on hitscan/melee nodes.
pub const WEAPON_REACH: &str = "m_FEC435C6";
/// Weapon spread ring inner/count parameter.
pub const SPREAD_RING_PARAM_A: &str = "m_0D30E40C";
/// Weapon spread ring angular parameter.
pub const SPREAD_RING_PARAM_B: &str = "m_6425FFB9";
/// Weapon spread ring secondary count parameter.
pub const SPREAD_RING_PARAM_C: &str = "m_A2A9890A";
/// Weapon spread ring twist/jitter parameter.
pub const SPREAD_RING_PARAM_D: &str = "m_B19BD35D";
/// Weapon spread ring distribution flag.
pub const SPREAD_RING_PARAM_E: &str = "m_E2FD6F04";
/// Hitscan/modifyHealth healing flag (`0` means healing).
pub const MODIFY_HEALTH_TYPE: &str = "m_93CDFD2F";
/// Hitscan affects-ally flag (`1` means enabled).
pub const HITSCAN_AFFECTS_ALLY_FLAG: &str = "m_09528B11";
/// Hitscan ally-healing flag (default enabled).
pub const HITSCAN_ALLY_HEAL_FLAG: &str = "m_50C84E9E";
/// Hitscan affects-enemy flag (default enabled).
pub const HITSCAN_AFFECTS_ENEMY_FLAG: &str = "m_3E7A533D";
/// Hitscan damage falloff start distance.
pub const HITSCAN_FALLOFF_START: &str = "m_EAD7F104";
/// Hitscan damage falloff end distance.
pub const HITSCAN_FALLOFF_END: &str = "m_157E5BC5";
/// Hitscan damage falloff floor multiplier.
pub const HITSCAN_FALLOFF_FLOOR: &str = "m_72A81154";
/// Hitscan extra critical multiplier override.
pub const HITSCAN_EXTRA_CRIT_MULT: &str = "m_BC54C84B";
/// Hitscan explicit critical multiplier override.
pub const HITSCAN_CRIT_MULT: &str = "m_A872C70E";
/// Knockback base horizontal speed.
pub const KNOCKBACK_BASE_HORIZONTAL: &str = "m_E33EFEE1";
/// Knockback base upward speed / ring upward factor.
pub const KNOCKBACK_UPWARD: &str = "m_10399AE7";
/// Knockback ring horizontal factor.
pub const KNOCKBACK_RING_HORIZONTAL: &str = "m_579D7CFF";
/// Knockback upward velocity floor / pop component.
pub const KNOCKBACK_UPWARD_FLOOR: &str = "m_583C208B";
/// Knockback ring secondary scaling factor.
pub const KNOCKBACK_RING_SCALE: &str = "m_9102DA3F";
/// Terrain rebound wall flag.
pub const REBOUND_WALL: &str = "m_D9EFD182";
/// Terrain rebound floor flag.
pub const REBOUND_FLOOR: &str = "m_8BCA0BAF";
/// Terrain rebound ceiling flag.
pub const REBOUND_CEILING: &str = "m_E94D94BA";
/// Terrain rebound off-actors flag.
pub const REBOUND_ACTOR: &str = "m_DF0FE3D5";
/// Terrain rebound maximum bounce count.
pub const REBOUND_LIMIT: &str = "m_360294F0";
/// Terrain rebound normal velocity retention.
pub const REBOUND_NORMAL_RETENTION: &str = "m_0D20DAFD";
/// Terrain rebound tangent velocity retention.
pub const REBOUND_TANGENT_RETENTION: &str = "m_C29D35E8";
/// Terrain rebound sideways velocity retention.
pub const REBOUND_SIDEWAYS_RETENTION: &str = "m_2F054D7D";
/// Terrain rebound uphill velocity retention.
pub const REBOUND_UPHILL_RETENTION: &str = "m_A28234C2";
/// Terrain rebound tangent loss per second.
pub const REBOUND_TANGENT_LOSS: &str = "m_CE33458D";
/// Terrain rebound sideways loss per second.
pub const REBOUND_SIDEWAYS_LOSS: &str = "m_F28BB504";
/// Terrain rebound uphill loss per second.
pub const REBOUND_UPHILL_LOSS: &str = "m_7D58A06F";
/// Terrain rebound downhill loss per second.
pub const REBOUND_DOWNHILL_LOSS: &str = "m_446C07E6";
/// Projectile controller config / owner link field.
pub const PROJECTILE_CONTROLLER_LINK: &str = "m_F198FD3A";

// --- Deployables, mines, targeting & combat ---

/// Impact-mine / proximity trigger target result variable.
pub const TRACK_TARGETS_TRIGGER_VAR: &str = "m_1B89EA79";
/// Impact-mine detonation / cart tracking target result variable.
pub const TRACK_TARGETS_DETONATE_VAR: &str = "m_8A2905A0";
/// Impact-mine / proximity predicate expression field.
pub const PREDICATE_CONDITION_EXPR: &str = "m_D99EF254";
/// Impact-mine / presenter synced variable binding list.
pub const PRESENTER_BINDING_VAR: &str = "m_8BF03679";
/// Impact-mine / movement modifier scale value field.
pub const MODIFIER_VALUE_EXPR: &str = "m_60DB8F99";
/// Impact-mine duration/config field.
pub const IMPACT_MINE_CONFIG: &str = "m_6F0C0343";
/// Proximity trigger radius / delay config field.
pub const PROXIMITY_PARAM_A: &str = "m_3B671E99";
/// Proximity trigger secondary radius / interval field.
pub const PROXIMITY_PARAM_B: &str = "m_A76A8CF6";
/// Proximity trigger tertiary flag / state field.
pub const PROXIMITY_PARAM_C: &str = "m_FA3ECC43";
/// Amplification matrix stat/multiplier field A.
pub const AMP_MATRIX_PARAM_A: &str = "m_029060AC";
/// Amplification matrix geometry/multiplier field B.
pub const AMP_MATRIX_PARAM_B: &str = "m_5CFFCBAE";
/// Amplification matrix healing/damage flag C.
pub const AMP_MATRIX_PARAM_C: &str = "m_5E6F1B8B";
/// Amplification matrix width/extent D.
pub const AMP_MATRIX_PARAM_D: &str = "m_6AA5D70F";
/// Amplification matrix height/extent E.
pub const AMP_MATRIX_PARAM_E: &str = "m_893AABFC";
/// Amplification matrix filter/owner F.
pub const AMP_MATRIX_PARAM_F: &str = "m_E9517777";
/// Amplification matrix effect/state G.
pub const AMP_MATRIX_PARAM_G: &str = "m_F60AA143";
/// Amplification matrix modifier H.
pub const AMP_MATRIX_PARAM_H: &str = "m_F7872851";
/// View-targeting max distance / radius field.
pub const VIEW_TARGET_RADIUS: &str = "m_2AFC083F";
/// View-targeting half-angle / cone field.
pub const VIEW_TARGET_ANGLE: &str = "m_503F0304";
/// View-targeting occlusion / LOS field.
pub const VIEW_TARGET_LOS: &str = "m_66B151A2";
/// View-targeting slot/priority field.
pub const VIEW_TARGET_PRIORITY: &str = "m_84E5DE4E";
/// View-targeting cylinder/width field.
pub const VIEW_TARGET_WIDTH: &str = "m_9EAAA93E";
/// View-targeting relation/filter field.
pub const VIEW_TARGET_RELATION: &str = "m_ABC68B33";
/// Owner-wire deployable field A.
pub const OWNER_WIRE_PARAM_A: &str = "m_1A76C130";
/// Owner-wire deployable field B.
pub const OWNER_WIRE_PARAM_B: &str = "m_2BBEEAB8";
/// Owner-wire deployable field C.
pub const OWNER_WIRE_PARAM_C: &str = "m_75408640";
/// Owner-wire deployable field D.
pub const OWNER_WIRE_PARAM_D: &str = "m_F4669F53";
/// Pet model attachment bone / transform field A.
pub const PET_ATTACH_PARAM_A: &str = "m_3E3E203A";
/// Pet model attachment bone / transform field B.
pub const PET_ATTACH_PARAM_B: &str = "m_4B679A9F";
/// Pet model attachment bone / transform field C.
pub const PET_ATTACH_PARAM_C: &str = "m_7E42F868";
/// Pet model attachment bone / transform field D.
pub const PET_ATTACH_PARAM_D: &str = "m_888BCD8B";
/// Volley hit reaction / target filter field.
pub const VOLLEY_HIT_FILTER: &str = "m_244723D6";
/// Deployable stepping / movement override field A.
pub const DEPLOYABLE_STEP_PARAM_A: &str = "m_A9561CA0";
/// Deployable stepping / movement override field B.
pub const DEPLOYABLE_STEP_PARAM_B: &str = "m_BC5E91CF";
/// Health pool / target descriptor inner value field.
pub const HEALTH_POOL_DESCRIPTOR: &str = "m_0D09D2D9";
/// Health pool extraction capacity field.
pub const HEALTH_POOL_CAPACITY: &str = "m_1EB5A024";
/// Mine end-state variable binding field.
pub const MINE_END_STATE_FIELD: &str = "m_ADEB6E05";
/// Spatial query cylinder / radius override field.
pub const SPATIAL_QUERY_RADIUS: &str = "m_8B707686";
/// Player projectile owner / charge reference field.
pub const PLAYER_PROJECTILE_REF: &str = "m_7D7C86A1";
/// Snapshot arming readiness field.
pub const SNAPSHOT_ARMING_VAR: &str = "m_143D4C5B";
/// Snapshot projection variable binding field.
pub const SNAPSHOT_PROJECTION_VAR: &str = "m_45216F79";

// --- Entity filter, native queries & room_script_world ---

/// Entity filter relation/team mode.
pub const ENTITY_FILTER_RELATION: &str = "m_66747E7D";
/// Entity filter secondary category/flag.
pub const ENTITY_FILTER_CATEGORY: &str = "m_89831602";
/// Entity filter alive/dead mask.
pub const ENTITY_FILTER_ALIVE_MASK: &str = "m_84065FD1";
/// Entity filter include-self flag.
pub const ENTITY_FILTER_INCLUDE_SELF: &str = "m_1E14CCA8";
/// Entity filter exclude/type flag.
pub const ENTITY_FILTER_TYPE_MASK: &str = "m_4EA686DB";
/// Entity filter tag list / requirement.
pub const ENTITY_FILTER_TAGS: &str = "m_27CF71D5";
/// Entity filter source / anchor override.
pub const ENTITY_FILTER_SOURCE: &str = "m_57DAE1B5";
/// Entity filter max-range / distance limit.
pub const ENTITY_FILTER_MAX_RANGE: &str = "m_8B2A4DF3";
/// Entity filter custom team / owner comparison.
pub const ENTITY_FILTER_OWNER_MODE: &str = "m_9C7BD8B8";
/// Entity filter sorting / priority selector.
pub const ENTITY_FILTER_SORT: &str = "m_B486603E";
/// Native expression parameter / tuning GUID wrapper field.
pub const NATIVE_PARAM: &str = "m_DBF61E9A";
/// Native query extra operand A.
pub const NATIVE_OPERAND_A: &str = "m_2BA6230F";
/// Native query extra operand B.
pub const NATIVE_OPERAND_B: &str = "m_5912C8DF";
/// Native query extra operand C.
pub const NATIVE_OPERAND_C: &str = "m_5A72EEF5";
/// Native query extra operand D.
pub const NATIVE_OPERAND_D: &str = "m_C9E6F46B";
/// NPC pair query operand A.
pub const NPC_QUERY_PARAM_A: &str = "m_00903303";
/// NPC pair query operand B.
pub const NPC_QUERY_PARAM_B: &str = "m_C5D0FA56";
/// NPC pair query operand C.
pub const NPC_QUERY_PARAM_C: &str = "m_C8655030";
/// NPC pair query operand D.
pub const NPC_QUERY_PARAM_D: &str = "m_F00C2F3D";
/// Owner ability operand A.
pub const OWNER_ABILITY_PARAM_A: &str = "m_4BA4C058";
/// Owner ability operand B.
pub const OWNER_ABILITY_PARAM_B: &str = "m_4E87690F";
/// Shared owner/NPC ability target operand.
pub const ABILITY_TARGET_OPERAND: &str = "m_92D12BE6";
/// Vitals/tags comparison field A.
pub const VITALS_TAG_PARAM_A: &str = "m_41B10FF2";
/// Vitals/tags comparison field B.
pub const VITALS_TAG_PARAM_B: &str = "m_60703B1E";

// --- Presentation, PvP mode, scene assets & voice ---

/// Objective goal / presentation heading text asset field.
pub const OBJECTIVE_HEADING_ASSET: &str = "m_05706D1C";
/// Final music / objective goal / assembly controller asset field.
pub const ASSEMBLY_EFFECT_ASSET: &str = "m_262AE982";
/// Assembly picker selection field.
pub const ASSEMBLY_PICKER_OPTION: &str = "m_33DA5163";
/// Synced presenter/mode binding output variable field.
pub const PRESENTER_BINDING_OUTPUT: &str = "m_452862E6";
/// Cart drive speed/direction input field.
pub const CART_DRIVE_PARAM: &str = "m_625C2727";
/// Placed voice / control HUD phase identifier field.
pub const PHASE_VOICE_PARAM: &str = "m_67FD6A60";
/// Spawn anchor position/tag field.
pub const SPAWN_ANCHOR_TAG: &str = "m_6D10093E";
/// Cart progress tracking field A.
pub const CART_TRACKING_PARAM_A: &str = "m_7B2B3F5C";
/// Cart progress tracking field B.
pub const CART_TRACKING_PARAM_B: &str = "m_814F8EC3";
/// Cart progress tracking field C.
pub const CART_TRACKING_PARAM_C: &str = "m_F2805C84";
/// Respawn candidate filter field A.
pub const RESPAWN_CANDIDATE_PARAM_A: &str = "m_A70DB860";
/// Respawn candidate filter field B.
pub const RESPAWN_CANDIDATE_PARAM_B: &str = "m_B7A3CF78";
/// Route gate door / capture setup / spawns_ai identifier field.
pub const MODE_PLACEMENT_BINDING: &str = "m_B5051BCE";
/// Capture setup secondary binding field.
pub const CAPTURE_SETUP_PARAM: &str = "m_B60ABDA4";
/// Control HUD phase transition parameter.
pub const CONTROL_HUD_PHASE_PARAM: &str = "m_E75DF5AC";
/// Placed voice / assembly controller message parameter.
pub const MESSAGE_CONTROLLER_PARAM: &str = "m_F0F0720B";
/// Combat voice stimulus parameter field.
pub const VOICE_STIMULUS_PARAM: &str = "m_0DBAFD7F";
/// Combat voice rule/filter parameter field.
pub const VOICE_FILTER_PARAM: &str = "m_FDD34C25";

// --- Nested / dotted-path fields ---

/// Nested identifier wrapper field (`m_0FC04765.m_identifier`).
pub const IDENTIFIER_WRAPPER: &str = "m_0FC04765";
/// Nested subgraph wrapper hop (`m_36F7B64C.m_36F7B64C.m_C974E369.m_graph`).
pub const SUBGRAPH_WRAPPER: &str = "m_36F7B64C";
/// Nested subgraph descriptor inside [`SUBGRAPH_WRAPPER`].
pub const SUBGRAPH_DESCRIPTOR: &str = "m_C974E369";
/// Subgraph plug graph reference field (`m_*Plug.m_FF3DAF1E`).
pub const SUBGRAPH_PLUG_GRAPH: &str = "m_FF3DAF1E";
/// Presentation / practice subgraph plug wrapper (`m_5B10D01F.m_FF3DAF1E`).
pub const SUBGRAPH_PLUG_WRAPPER: &str = "m_5B10D01F";
/// Spread axis A degrees (`m_5EC1EB38.m_7F0FED02`).
pub const SPREAD_AXIS_A_DEGREES: &str = "m_7F0FED02";
/// Spread axis B degrees (`m_5EC1EB38.m_429A6C85`).
pub const SPREAD_AXIS_B_DEGREES: &str = "m_429A6C85";
/// Voice / body-phase target inner reference (`m_target.m_1199BFE0`).
pub const TARGET_INNER_REF: &str = "m_1199BFE0";
/// Volley/hit damage modifier nested block (`*.m_277A4ECA`).
pub const DAMAGE_MODIFIER_BLOCK: &str = "m_277A4ECA";
/// Volley direct-hit secondary modifier (`m_6396149F.m_0A5ED456`).
pub const DIRECT_HIT_SECONDARY: &str = "m_0A5ED456";
/// Volley secondary launch config block (`m_55E8761C`).
pub const VOLLEY_SECONDARY_CONFIG: &str = "m_55E8761C";
/// Secondary launch config parameter A (`m_55E8761C.m_12654E6E`).
pub const VOLLEY_SECONDARY_PARAM_A: &str = "m_12654E6E";
/// Secondary launch config parameter B (`m_55E8761C.m_1A15C84F`).
pub const VOLLEY_SECONDARY_PARAM_B: &str = "m_1A15C84F";
/// Secondary launch config parameter C (`m_55E8761C.m_147777B3`).
pub const VOLLEY_SECONDARY_PARAM_C: &str = "m_147777B3";
/// Blast hit inner parameter (`m_D2D11CE9.m_2FE97560`).
pub const BLAST_HIT_PARAM: &str = "m_2FE97560";
/// Nested health-pool / graph spec wrapper (`m_69F4B52C.m_6525E98B`).
pub const HEALTH_SPEC_WRAPPER: &str = "m_69F4B52C";
/// Nested health-pool / graph spec inner block (`m_69F4B52C.m_6525E98B`).
pub const HEALTH_SPEC_INNER: &str = "m_6525E98B";
/// Control HUD stage value inner field (`m_value.m_92829780`).
pub const CONTROL_STAGE_VALUE: &str = "m_92829780";
/// Owner ability scalar parameter A (`m_6386E7B4.m_value`).
pub const OWNER_SCALAR_A: &str = "m_6386E7B4";
/// Owner ability scalar parameter B (`m_60B6AF94.m_value`).
pub const OWNER_SCALAR_B: &str = "m_60B6AF94";
/// Owner ability scalar parameter C (`m_33C8E790.m_value`).
pub const OWNER_SCALAR_C: &str = "m_33C8E790";
/// Expression / message value list parameter (`m_B2ABF4FF`).
pub const EXPRESSION_VALUE_PARAM: &str = "m_B2ABF4FF";

// --- Additional projectile, combat, voice, HUD & player lifecycle fields ---

/// Enemy policy melee/range override field (`m_05BE62DD`).
pub const ENEMY_RANGE_OVERRIDE: &str = "m_05BE62DD";
/// Projectile launch spread/jitter field (`m_1C78B91C`).
pub const LAUNCH_PATTERN_PARAM: &str = "m_1C78B91C";
/// Projectile launch upward lift vector (`m_22CE7F30`).
pub const LAUNCH_LIFT_VECTOR: &str = "m_22CE7F30";
/// Player ability extra config field (`m_3273B2AB`).
pub const PLAYER_ABILITY_EXTRA_CFG: &str = "m_3273B2AB";
/// Scene asset subscriber flag (`m_39B47960`).
pub const SCENE_SUBSCRIBER_FLAG: &str = "m_39B47960";
/// Blast hit owner attribution flag (`m_49F60FB8`).
pub const BLAST_OWNER_PARAM: &str = "m_49F60FB8";
/// Room membership transition plug/flag (`m_4AEEE6A1`).
pub const MEMBERSHIP_TRANSITION_PARAM: &str = "m_4AEEE6A1";
/// Player lifecycle output variable field (`m_505472EF`).
pub const PLAYER_LIFECYCLE_OUT_VAR: &str = "m_505472EF";
/// Encounter sync var enabled flag (`m_56341592`).
pub const ENCOUNTER_SYNC_ENABLED: &str = "m_56341592";
/// Projectile gravity acceleration field (`m_599AB8D7`).
pub const PROJECTILE_GRAVITY_ACCEL: &str = "m_599AB8D7";
/// Projectile sticky flag (`m_5A05F629`).
pub const PROJECTILE_STICK_FLAG: &str = "m_5A05F629";
/// Direct hit ally collision radius (`m_71A4B759`).
pub const DIRECT_HIT_ALLY_RADIUS: &str = "m_71A4B759";
/// Status attachment source inner field (`m_81A364DE`).
pub const STATUS_ATTACH_SOURCE_INNER: &str = "m_81A364DE";
/// Projectile terrain collision config (`m_8236947A`).
pub const PROJECTILE_TERRAIN_CONFIG: &str = "m_8236947A";
/// Status script config var list (`m_89C93A57`).
pub const STATUS_CONFIG_VAR_LIST: &str = "m_89C93A57";
/// Blast hit distance/falloff scalar (`m_8A3E3883`).
pub const BLAST_FALLOFF_SCALAR: &str = "m_8A3E3883";
/// PvE voice condition/flag field (`m_8C8C5285`).
pub const PVE_VOICE_CONDITION: &str = "m_8C8C5285";
/// Projectile terrain collision radius value (`m_9655ED90`).
pub const PROJECTILE_TERRAIN_RADIUS: &str = "m_9655ED90";
/// Control HUD rotation selector plug (`m_A5EF385D`).
pub const CONTROL_HUD_ROTATION_PLUG: &str = "m_A5EF385D";
/// PvE voice initial delay (`m_B0263D2D`).
pub const PVE_VOICE_DELAY: &str = "m_B0263D2D";
/// Blast hit ring scalar (`m_B399CACB`).
pub const BLAST_RING_SCALAR: &str = "m_B399CACB";
/// Encounter fallback presenter binding list (`m_BF5B22B7`).
pub const ENCOUNTER_BINDING_FALLBACK: &str = "m_BF5B22B7";
/// Voice definition asset reference (`m_C6C61CB0`).
pub const VOICE_DEFINITION_ASSET: &str = "m_C6C61CB0";
/// Player lifecycle secondary field (`m_C98661CF`).
pub const PLAYER_LIFECYCLE_PARAM: &str = "m_C98661CF";
/// Projectile gravity disable flag (`m_D0C4CF49`).
pub const PROJECTILE_GRAVITY_DISABLE: &str = "m_D0C4CF49";
/// Player ability secondary scalar value (`m_D82DB14B`).
pub const PLAYER_ABILITY_SCALAR_B: &str = "m_D82DB14B";
/// Scene asset voice definition block (`m_DA4846A5`).
pub const SCENE_VOICE_DEF_BLOCK: &str = "m_DA4846A5";
/// PvE voice repeat gap (`m_E0E02BD4`).
pub const PVE_VOICE_GAP: &str = "m_E0E02BD4";
/// Projectile terrain rebound config block (`m_E365DB20`).
pub const PROJECTILE_REBOUND_CONFIG: &str = "m_E365DB20";
/// Projectile optional lifetime/expiry field (`m_EEB99E41`).
pub const PROJECTILE_EXPIRY_FIELD: &str = "m_EEB99E41";
/// PvE voice secondary filter field (`m_FC2F7AAA`).
pub const PVE_VOICE_FILTER: &str = "m_FC2F7AAA";

mod vm_fields;
/// `STUStatescriptStateGameMessageEntry` branch plug fired when the subscribed message arrives.
pub const MESSAGE_ENTRY_BRANCH_PLUG: &str = "m_452862E6";

pub use vm_fields::*;
