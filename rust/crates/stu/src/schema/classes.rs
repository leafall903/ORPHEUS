//! Semantic names for reverse-engineered `STU_XXXXXXXX` class identifiers.
//!
//! Grouped by domain: weapons/projectiles, deployables/combat, native queries/VM,
//! and presentation/mode/scene/wire.

// --- Weapons, projectiles & hitscan ---

/// Ring-distributed pellet launch configuration (`m_launch`).
pub const LAUNCH_RING_PATTERN: &str = "STU_613BDDB0";
/// Random-cone fan spread launch configuration (shotguns / scatter hitscan).
pub const LAUNCH_FAN_SPREAD: &str = "STU_1145C42E";
/// Direct single-projectile launch configuration.
pub const LAUNCH_DIRECT_PROJECTILE: &str = "STU_239B571E";
/// Terrain/actor rebound coefficient block on a volley config.
pub const PROJECTILE_TERRAIN_REBOUND: &str = "STU_3FE1A93B";
/// Volley impact-spawn payload (entity definition + optional on-spawn script).
pub const VOLLEY_IMPACT_SPAWN: &str = "STU_78BF9026";
/// Entity definition asset wrapper inside a volley spawn payload.
pub const VOLLEY_ENTITY_DEF_WRAPPER: &str = "STU_8556841E";
/// Projectile natural-expiry secondary volley transition (build 104319 profile).
pub const VOLLEY_EXPIRY_TRANSITION: &str = "STU_DB5FDC79";
/// Projectile / volley state node checked for charge receiver links.
pub const CHARGE_VOLLEY_STATE: &str = "STU_37D754C8";

// --- Deployables, mines, targeting & combat ---

/// Impact-spawn descriptor referencing deployed entity definition and script.
pub const IMPACT_SPAWN_DESCRIPTOR: &str = "STU_105E1BCC";
/// Emptiness / predicate condition wrapper gating a target variable.
pub const CONDITION_PREDICATE_WRAPPER: &str = "STU_3387AB5D";
/// Actor-attached or placed-device health/target descriptor.
pub const DEPLOYABLE_HEALTH_DESC: &str = "STU_919FD47C";
/// Proximity / trigger scan state for deployed devices.
pub const PROXIMITY_TRIGGER_STATE: &str = "STU_431F3FCC";
/// View-targeting candidate cone/range query config.
pub const VIEW_TARGET_QUERY: &str = "STU_153DF0E5";
/// View-targeting LOS/filter config wrapper.
pub const VIEW_TARGET_FILTER: &str = "STU_2399BBA2";
/// View-targeting distance/angle weight config.
pub const VIEW_TARGET_WEIGHT: &str = "STU_2FD4C482";
/// View-targeting secondary occlusion/priority rule.
pub const VIEW_TARGET_RULE: &str = "STU_AD7331B0";
/// Movement modifier state (including `server_only` dash/drive modifiers).
pub const MOVEMENT_MODIFIER_STATE: &str = "STU_316CFEF2";
/// Duplicate / echo copy hero-selection state descriptor.
pub const DUPLICATE_TARGET_STATE: &str = "STU_32E6E4D8";
/// Duplicate / echo copy lifecycle/revert state descriptor.
pub const DUPLICATE_LIFECYCLE_STATE: &str = "STU_7D7D2470";
/// Player projectile owner-filter / hit-check node.
pub const PLAYER_PROJECTILE_CHECK: &str = "STU_357DABBB";
/// Owner-wire deployable creation/tracking binding node.
pub const OWNER_WIRE_BINDING: &str = "STU_582E0D5F";
/// Owner-wire deployable state descriptor node.
pub const OWNER_WIRE_DESCRIPTOR: &str = "STU_F6AAC17F";
/// Pet model attachment transform/parent bone config.
pub const PET_MODEL_ATTACHMENT: &str = "STU_72DDE005";
/// Emplaced sentry turret targeting/firing state node.
pub const SENTRY_TURRET_STATE: &str = "STU_CDB8DEF3";
/// Array / list entity filter wrapper used in proximity & targeting queries.
pub const TARGET_ARRAY_FILTER: &str = "STU_B5A0CAF0";
/// Tagged entity / placement metadata query config.
pub const ENTITY_TAG_METADATA: &str = "STU_A3DEF368";
/// ConfigVar holding an entity reference (voice / projectile / owner queries).
pub const CONFIG_VAR_ENTITY_REF: &str = "STU_06610EBC";
/// ConfigVar asset/tag literal wrapper used in voice/projectile/NPC queries.
pub const CONFIG_VAR_ASSET_TAG: &str = "STU_AC829876";

// --- Native STU expressions & room_script_world queries ---

/// Native float lookup wrapper (`m_DBF61E9A` -> tuning GUID).
pub const NATIVE_TUNING_LOOKUP: &str = "STU_082FA44E";
/// Inner GUID literal payload for `NATIVE_TUNING_LOOKUP`.
pub const NATIVE_TUNING_GUID: &str = "STU_D9BDAA46";
/// Native query returning the current game mode / room entity.
pub const NATIVE_MODE_ENTITY: &str = "STU_9622CAD6";
/// Native query returning entity position / transform vector.
pub const NATIVE_ENTITY_POSITION: &str = "STU_021D01CD";
/// Native query returning NPC target / aim entity.
pub const NATIVE_NPC_TARGET: &str = "STU_0340A42A";
/// Native query inspecting practice/owner entity state.
pub const NATIVE_ENTITY_STATE_QUERY: &str = "STU_1FF67CA6";
/// Native query returning entity facing / forward vector.
pub const NATIVE_ENTITY_FACING: &str = "STU_24087C9E";
/// Native query returning player hero/role metadata.
pub const NATIVE_PLAYER_METADATA: &str = "STU_295D117D";
/// Native query returning owner ability cooldown/charge state.
pub const NATIVE_ABILITY_STATE: &str = "STU_310D6529";
/// Native query returning actor team / relation.
pub const NATIVE_ENTITY_TEAM: &str = "STU_37F20D24";
/// Native query returning NPC navigation / pathfinding target.
pub const NATIVE_NPC_NAV_QUERY: &str = "STU_4049CF77";
/// Native query returning actor alive/active status.
pub const NATIVE_ACTOR_STATUS: &str = "STU_4A101787";
/// Native query returning owner ability weapon/slot state.
pub const NATIVE_ABILITY_SLOT: &str = "STU_4C96470A";
/// Native query returning actor velocity / speed metric.
pub const NATIVE_ACTOR_VELOCITY: &str = "STU_65ABFCCC";
/// Native query returning distance / range between entities.
pub const NATIVE_ENTITY_DISTANCE: &str = "STU_66F3B89E";
/// Native query returning encounter / wave actor metadata.
pub const NATIVE_ENCOUNTER_QUERY: &str = "STU_7BD2CA19";
/// Native query returning actor eye / hardpoint position.
pub const NATIVE_HARDPOINT_QUERY: &str = "STU_967463AB";
/// Native query returning room/map anchor or objective transform.
pub const NATIVE_ANCHOR_QUERY: &str = "STU_A77AC2AC";
/// Native query checking ability/entity creation capability.
pub const NATIVE_ENTITY_CAPABILITY: &str = "STU_B182C5C9";
/// Native expression wrapper for charge/effect parameter tuples.
pub const NATIVE_CHARGE_EFFECT_PARAMS: &str = "STU_B3E67A36";
/// Native query returning owner ability target/landing point.
pub const NATIVE_ABILITY_LANDING: &str = "STU_D3685C04";
/// Native query returning player match / lobby flag.
pub const NATIVE_MATCH_FLAG: &str = "STU_D3EB8D87";
/// Native query returning player spawn / room membership status.
pub const NATIVE_ROOM_MEMBERSHIP: &str = "STU_DAAE1875";
/// Native query returning actor health / pool ratio.
pub const NATIVE_ACTOR_HEALTH_RATIO: &str = "STU_DB742151";
/// Native query returning player equipped cosmetic/skin reference.
pub const NATIVE_EQUIPPED_COSMETIC: &str = "STU_E72F6348";
/// Native query returning player on-fire / score metric.
pub const NATIVE_ON_FIRE_METRIC: &str = "STU_EB216A0B";
/// Native query returning actor grounding / contact state.
pub const NATIVE_ACTOR_GROUNDED: &str = "STU_ED45C5E8";
/// Native query returning owner ability secondary target.
pub const NATIVE_ABILITY_TARGET: &str = "STU_ED807E07";
/// Native query returning actor capsule / volume bounds.
pub const NATIVE_ACTOR_BOUNDS: &str = "STU_EE66D6C3";
/// Native query returning owner ability resource/ammo state.
pub const NATIVE_ABILITY_RESOURCE: &str = "STU_F4C77F4A";
/// Native query returning actor yaw / pitch angles.
pub const NATIVE_ACTOR_ANGLES: &str = "STU_FC99C77E";

// --- Presentation, PvP mode, scene assets, voice & snapshot wire ---

/// Cart / payload progress tracking node.
pub const CART_TRACKING_STATE: &str = "STU_0A6BE10E";
/// Game controller root mode configuration node.
pub const GAME_CONTROLLER_MODE_CONFIG: &str = "STU_0E913A0B";
/// Route gate effect / visual toggle state node.
pub const ROUTE_GATE_EFFECT_STATE: &str = "STU_0F647E55";
/// Objective / cart HUD text/heading binding state node.
pub const OBJECTIVE_HEADING_STATE: &str = "STU_100EF8C2";
/// Wire snapshot arming / deploy readiness state node.
pub const SNAPSHOT_ARMING_STATE: &str = "STU_12F5D52D";
/// Wire snapshot entity projection node.
pub const SNAPSHOT_PROJECTION_STATE: &str = "STU_1470EF32";
/// Objective registration body phase state node.
pub const OBJECTIVE_BODY_PHASE: &str = "STU_1D719351";
/// Control HUD phase transition state node.
pub const CONTROL_HUD_PHASE: &str = "STU_2F07848F";
/// Objective respawn candidate selector state node.
pub const RESPAWN_CANDIDATE_SELECTOR: &str = "STU_2F4E2E3F";
/// Model attachment / presenter visibility binding node.
pub const PRESENTER_MODEL_ATTACHMENT: &str = "STU_33A46033";
/// Generic graph state node carrying synced presenter/mode bindings.
pub const PRESENTER_BINDING_STATE: &str = "STU_38EE1100";
/// Cart / payload drive & push-block physics state node.
pub const CART_DRIVE_STATE: &str = "STU_49FE0019";
/// Presentation binding animation/clip descriptor node.
pub const PRESENTATION_CLIP_STATE: &str = "STU_4BD2E886";
/// Practice Range target console/pedestal interaction node.
pub const PRACTICE_CONSOLE_STATE: &str = "STU_550D0C5C";
/// Message / topic listener & event dispatch state node.
pub const MESSAGE_DISPATCH_STATE: &str = "STU_57692020";
/// PvE encounter director host state node.
pub const PVE_ENCOUNTER_STATE: &str = "STU_5D1A2B26";
/// Presenter / route-gate visibility effect node.
pub const PRESENTER_EFFECT_STATE: &str = "STU_691BFA55";
/// Objective HUD / goal progress value binding node.
pub const OBJECTIVE_GOAL_BINDING: &str = "STU_6A926B21";
/// Wire snapshot replicated state-variable group node.
pub const SNAPSHOT_VAR_GROUP: &str = "STU_77E13026";
/// Practice Range target picker UI binding node.
pub const PRACTICE_PICKER_STATE: &str = "STU_8985E00A";
/// PvE encounter wave trigger / spawn node.
pub const PVE_WAVE_TRIGGER: &str = "STU_9028E035";
/// Shared map/mode/practice asset descriptor wrapper.
pub const MODE_ASSET_DESCRIPTOR: &str = "STU_9D7BF987";
/// Route gate door open/close animation state node.
pub const ROUTE_GATE_DOOR_STATE: &str = "STU_B1FA9C2A";
/// Presentation binding scoreboard / summary attachment node.
pub const PRESENTATION_SUMMARY_STATE: &str = "STU_B49F8723";
/// Opening guidance / countdown presenter state node.
pub const OPENING_GUIDANCE_STATE: &str = "STU_B9898052";
/// Presentation binding audio/music trigger state node.
pub const PRESENTATION_AUDIO_STATE: &str = "STU_BCD1C634";
/// Shared mode/practice objective overlay node.
pub const OBJECTIVE_OVERLAY_STATE: &str = "STU_BD02E168";
/// Presentation binding secondary HUD attachment node.
pub const PRESENTATION_HUD_ATTACHMENT: &str = "STU_BD6CC023";
/// Cart dwell / handoff feedback state node.
pub const CART_DWELL_FEEDBACK: &str = "STU_C43F9944";
/// Wire snapshot state projection helper node.
pub const SNAPSHOT_PROJECTION_HELPER: &str = "STU_CBE8BDAA";
/// Control mode room/stage appearance provider node.
pub const CONTROL_APPEARANCE_PROVIDER: &str = "STU_CD46AF93";
/// Sound/effect/music callout action node.
pub const SOUND_EFFECT_CALLOUT: &str = "STU_DEBD057B";
/// Control mode stage selector state node.
pub const CONTROL_STAGE_SELECTOR: &str = "STU_E0A69706";
/// PvE encounter voice/cleanup host node.
pub const PVE_CLEANUP_STATE: &str = "STU_EE3B5B63";

// --- Additional combat, projectile, status, voice & player lifecycle classes ---

/// Player ability modifier / status graph class (`STU_1E356736`).
pub const PLAYER_MODIFIER_STATE_A: &str = "STU_1E356736";
/// Projectile terrain-collision radius config wrapper (`STU_20C861FB`).
pub const PROJECTILE_TERRAIN_RADIUS_CFG: &str = "STU_20C861FB";
/// Player lifecycle secondary aura/state marker (`STU_28839E23`).
pub const PLAYER_LIFECYCLE_STATE_MARKER: &str = "STU_28839E23";
/// Status script bone-attachment source expression (`STU_2B2E2F6D`).
pub const STATUS_ATTACH_SOURCE_EXPR: &str = "STU_2B2E2F6D";
/// Scene asset voice stimulus action node (`STU_353AF1A9`).
pub const SCENE_VOICE_STIMULUS_NODE: &str = "STU_353AF1A9";
/// Control HUD selection variable operand wrapper (`STU_3832D36C`).
pub const CONTROL_HUD_VAR_OPERAND: &str = "STU_3832D36C";
/// Room membership transition relay node (`STU_42578342`).
pub const MEMBERSHIP_TRANSITION_NODE: &str = "STU_42578342";
/// Player ability modifier / status graph class (`STU_4773DA56`).
pub const PLAYER_MODIFIER_STATE_B: &str = "STU_4773DA56";
/// Prepared scene asset entity filter class (`STU_4867E869`).
pub const SCENE_PREPARED_MARKER_CLASS: &str = "STU_4867E869";
/// Player ability modifier / status graph class (`STU_54A1A6B6`).
pub const PLAYER_MODIFIER_STATE_C: &str = "STU_54A1A6B6";
/// Player ability modifier / status graph class (`STU_6154B909`).
pub const PLAYER_MODIFIER_STATE_D: &str = "STU_6154B909";
/// Player ability modifier / status graph class (`STU_746F8777`).
pub const PLAYER_MODIFIER_STATE_E: &str = "STU_746F8777";
/// Projectile motion constant-velocity config (`STU_7A5DFFF8`).
pub const PROJECTILE_MOTION_CONSTANT: &str = "STU_7A5DFFF8";
/// Control HUD branch state class (`STU_94E489DB`).
pub const CONTROL_HUD_BRANCH_STATE: &str = "STU_94E489DB";
/// Projectile controller modifier state (`STU_96DB5529`).
pub const PROJECTILE_CTRL_MODIFIER_STATE: &str = "STU_96DB5529";
/// Health modifier condition class A (`STU_9AF0FA80`).
pub const HEALTH_MODIFIER_COND_A: &str = "STU_9AF0FA80";
/// Status script entity target argument wrapper (`STU_A58C1E63`).
pub const STATUS_ENTITY_ARG_WRAPPER: &str = "STU_A58C1E63";
/// Deployable / status server-side gate state (`STU_BB4AC733`).
pub const DEPLOYABLE_SERVER_GATE_STATE: &str = "STU_BB4AC733";
/// Player shot/lifecycle ability state (`STU_CA861E44`).
pub const PLAYER_ABILITY_TRIGGER_STATE: &str = "STU_CA861E44";
/// Enemy AI ability activation state (`STU_D3CDCF04`).
pub const ENEMY_ABILITY_ACTIVATION_STATE: &str = "STU_D3CDCF04";
/// Health modifier condition class B (`STU_D8CC6B10`).
pub const HEALTH_MODIFIER_COND_B: &str = "STU_D8CC6B10";
/// Projectile motion gravity/acceleration config (`STU_E1A5B579`).
pub const PROJECTILE_MOTION_GRAVITY: &str = "STU_E1A5B579";
/// Knockback / impulse modifier state (`STU_ED2B22BD`).
pub const MODIFY_KNOCKBACK_STATE: &str = "STU_ED2B22BD";
/// Player ability modifier / status graph class (`STU_EF4C12FB`).
pub const PLAYER_MODIFIER_STATE_F: &str = "STU_EF4C12FB";
/// Deployable spawning marker class (`STU_FBBC6291`).
pub const DEPLOYABLE_SPAWN_MARKER: &str = "STU_FBBC6291";
/// Player ability modifier / status graph class (`STU_FBFF5DE7`).
pub const PLAYER_MODIFIER_STATE_G: &str = "STU_FBFF5DE7";
/// Unsupported / special health modifier marker (`STU_FF3471E9`).
pub const SPECIAL_HEALTH_MODIFIER_STATE: &str = "STU_FF3471E9";

// --- StateScript & runtime STU class hashes ---

/// STU class `STU_005D99E6` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_005D99E6: &str = "STU_005D99E6";
/// STU class `STU_00707E1E` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_00707E1E: &str = "STU_00707E1E";
/// STU class `STU_008D30B1` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_008D30B1: &str = "STU_008D30B1";
/// STU class `STU_00A07297` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_00A07297: &str = "STU_00A07297";
/// STU class `STU_01178155` (first used in `script_init/vm/eval_routing.rs`).
pub const VM_CLASS_01178155: &str = "STU_01178155";
/// STU class `STU_038C32E8` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_038C32E8: &str = "STU_038C32E8";
/// STU class `STU_064A9E0D` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_064A9E0D: &str = "STU_064A9E0D";
/// STU class `STU_066B4605` (first used in `script_init/vm/nodes/begin_activate.rs`).
pub const STATE_CLASS_066B4605: &str = "STU_066B4605";
/// STU class `STU_06AB2ECE` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_06AB2ECE: &str = "STU_06AB2ECE";
/// STU class `STU_0762B33A` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_0762B33A: &str = "STU_0762B33A";
/// STU class `STU_08305297` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_08305297: &str = "STU_08305297";
/// STU class `STU_08D6BA6E` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_08D6BA6E: &str = "STU_08D6BA6E";
/// STU class `STU_09F9B1FE` (first used in `script_init/vm/effects/motion_waves.rs`).
pub const EFFECT_CLASS_09F9B1FE: &str = "STU_09F9B1FE";
/// STU class `STU_0AC15F78` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_0AC15F78: &str = "STU_0AC15F78";
/// STU class `STU_0BDBC7B2` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_0BDBC7B2: &str = "STU_0BDBC7B2";
/// STU class `STU_0C3A5D53` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_0C3A5D53: &str = "STU_0C3A5D53";
/// STU class `STU_0DB9E66B` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_0DB9E66B: &str = "STU_0DB9E66B";
/// STU class `STU_0F9E2904` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_0F9E2904: &str = "STU_0F9E2904";
/// STU class `STU_0FC6DAEA` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_0FC6DAEA: &str = "STU_0FC6DAEA";
/// STU class `STU_108E49CC` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_108E49CC: &str = "STU_108E49CC";
/// STU class `STU_1113EBD5` (first used in `script_init/vm/eval_routing.rs`).
pub const VM_CLASS_1113EBD5: &str = "STU_1113EBD5";
/// STU class `STU_111DA905` (first used in `script_init/vm/effects/kinematics_status.rs`).
pub const EFFECT_CLASS_111DA905: &str = "STU_111DA905";
/// STU class `STU_12F037C4` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_12F037C4: &str = "STU_12F037C4";
/// STU class `STU_1308AA6A` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_1308AA6A: &str = "STU_1308AA6A";
/// STU class `STU_14611C1B` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_14611C1B: &str = "STU_14611C1B";
/// STU class `STU_160F2578` (first used in `script_init/vm/nodes/begin_activate.rs`).
pub const STATE_CLASS_160F2578: &str = "STU_160F2578";
/// STU class `STU_17B517B9` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_17B517B9: &str = "STU_17B517B9";
/// STU class `STU_187D5125` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_187D5125: &str = "STU_187D5125";
/// STU class `STU_194D744E` (first used in `script_init/vm/effects/motion_waves.rs`).
pub const EFFECT_CLASS_194D744E: &str = "STU_194D744E";
/// STU class `STU_1A3FA5B0` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_1A3FA5B0: &str = "STU_1A3FA5B0";
/// STU class `STU_1B2CD7F2` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_1B2CD7F2: &str = "STU_1B2CD7F2";
/// STU class `STU_1C2CC6D5` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_1C2CC6D5: &str = "STU_1C2CC6D5";
/// STU class `STU_1CCEA5F7` (first used in `script_init/shapes/mod.rs`).
pub const SHAPE_CLASS_1CCEA5F7: &str = "STU_1CCEA5F7";
/// STU class `STU_1ECB66A0` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_1ECB66A0: &str = "STU_1ECB66A0";
/// STU class `STU_1ED4F039` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_1ED4F039: &str = "STU_1ED4F039";
/// STU class `STU_1F2DB0E9` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_1F2DB0E9: &str = "STU_1F2DB0E9";
/// STU class `STU_1F5ED928` (first used in `script_init/shapes/mod.rs`).
pub const SHAPE_CLASS_1F5ED928: &str = "STU_1F5ED928";
/// STU class `STU_200B27C5` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_200B27C5: &str = "STU_200B27C5";
/// STU class `STU_20DB8AB5` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_20DB8AB5: &str = "STU_20DB8AB5";
/// STU class `STU_20E18047` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_20E18047: &str = "STU_20E18047";
/// STU class `STU_21A13145` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_21A13145: &str = "STU_21A13145";
/// STU class `STU_2200A66D` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_2200A66D: &str = "STU_2200A66D";
/// STU class `STU_22926252` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_22926252: &str = "STU_22926252";
/// STU class `STU_23A00A53` (first used in `script_graph.rs`).
pub const GRAPH_CLASS_23A00A53: &str = "STU_23A00A53";
/// STU class `STU_250A27EF` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_250A27EF: &str = "STU_250A27EF";
/// STU class `STU_250DEABD` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_250DEABD: &str = "STU_250DEABD";
/// STU class `STU_25ECB55F` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_25ECB55F: &str = "STU_25ECB55F";
/// STU class `STU_295F1CDE` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_295F1CDE: &str = "STU_295F1CDE";
/// STU class `STU_2977339D` (first used in `script_init/shapes/mod.rs`).
pub const SHAPE_CLASS_2977339D: &str = "STU_2977339D";
/// STU class `STU_297E1A30` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_297E1A30: &str = "STU_297E1A30";
/// STU class `STU_29C4C486` (first used in `script_init/vm/transitions.rs`).
pub const VM_CLASS_29C4C486: &str = "STU_29C4C486";
/// STU class `STU_2E708EC1` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_2E708EC1: &str = "STU_2E708EC1";
/// STU class `STU_30667BB6` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_30667BB6: &str = "STU_30667BB6";
/// STU class `STU_309B0570` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_309B0570: &str = "STU_309B0570";
/// STU class `STU_3218BAEB` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_3218BAEB: &str = "STU_3218BAEB";
/// STU class `STU_33980609` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_33980609: &str = "STU_33980609";
/// STU class `STU_37072672` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_37072672: &str = "STU_37072672";
/// STU class `STU_383710EE` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_383710EE: &str = "STU_383710EE";
/// STU class `STU_3A276B3A` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_3A276B3A: &str = "STU_3A276B3A";
/// STU class `STU_3ACE35FB` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_3ACE35FB: &str = "STU_3ACE35FB";
/// STU class `STU_3BC72DE1` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_3BC72DE1: &str = "STU_3BC72DE1";
/// STU class `STU_3D419B63` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_3D419B63: &str = "STU_3D419B63";
/// STU class `STU_3E5D9838` (first used in `script_graph/store/catalog.rs`).
pub const GRAPH_CLASS_3E5D9838: &str = "STU_3E5D9838";
/// STU class `STU_3E7F59D8` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_3E7F59D8: &str = "STU_3E7F59D8";
/// STU class `STU_404DE6D3` (first used in `script_graph.rs`).
pub const GRAPH_CLASS_404DE6D3: &str = "STU_404DE6D3";
/// STU class `STU_40AC5AE4` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_40AC5AE4: &str = "STU_40AC5AE4";
/// STU class `STU_40E05F6B` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_40E05F6B: &str = "STU_40E05F6B";
/// STU class `STU_41484EE1` (first used in `script_init/vm/effects/placement_cast.rs`).
pub const EFFECT_CLASS_41484EE1: &str = "STU_41484EE1";
/// STU class `STU_41B3FC2B` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_41B3FC2B: &str = "STU_41B3FC2B";
/// STU class `STU_43994F1B` (first used in `script_init/shapes/mod.rs`).
pub const SHAPE_CLASS_43994F1B: &str = "STU_43994F1B";
/// STU class `STU_43B63AD0` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_43B63AD0: &str = "STU_43B63AD0";
/// STU class `STU_43CF7A79` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_43CF7A79: &str = "STU_43CF7A79";
/// STU class `STU_43DB06B1` (first used in `script_init/vm/effects/placement_cast.rs`).
pub const EFFECT_CLASS_43DB06B1: &str = "STU_43DB06B1";
/// STU class `STU_441B50E4` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_441B50E4: &str = "STU_441B50E4";
/// STU class `STU_4460419A` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_4460419A: &str = "STU_4460419A";
/// STU class `STU_4531992F` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_4531992F: &str = "STU_4531992F";
/// STU class `STU_45B0D2B2` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_45B0D2B2: &str = "STU_45B0D2B2";
/// STU class `STU_45D3C742` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_45D3C742: &str = "STU_45D3C742";
/// STU class `STU_45EDF12D` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_45EDF12D: &str = "STU_45EDF12D";
/// STU class `STU_4635C5E2` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_4635C5E2: &str = "STU_4635C5E2";
/// STU class `STU_473549CA` (first used in `script_init/vm/effects/tracking_ai.rs`).
pub const EFFECT_CLASS_473549CA: &str = "STU_473549CA";
/// STU class `STU_47703870` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_47703870: &str = "STU_47703870";
/// STU class `STU_4B02509E` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_4B02509E: &str = "STU_4B02509E";
/// STU class `STU_4BBC5D09` (first used in `script_graph/store/catalog.rs`).
pub const GRAPH_CLASS_4BBC5D09: &str = "STU_4BBC5D09";
/// STU class `STU_4BD39CFD` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_4BD39CFD: &str = "STU_4BD39CFD";
/// STU class `STU_4C3509FB` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_4C3509FB: &str = "STU_4C3509FB";
/// STU class `STU_4CB0950F` (first used in `script_init/vm/effects/motion_waves.rs`).
pub const EFFECT_CLASS_4CB0950F: &str = "STU_4CB0950F";
/// STU class `STU_4D076571` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_4D076571: &str = "STU_4D076571";
/// STU class `STU_4E2BCAAB` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_4E2BCAAB: &str = "STU_4E2BCAAB";
/// STU class `STU_4E59CD2E` (first used in `script_init/shapes/mod.rs`).
pub const SHAPE_CLASS_4E59CD2E: &str = "STU_4E59CD2E";
/// STU class `STU_4EC41E8A` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_4EC41E8A: &str = "STU_4EC41E8A";
/// STU class `STU_4FC9D3E1` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_4FC9D3E1: &str = "STU_4FC9D3E1";
/// STU class `STU_50BA775C` (first used in `script_graph/store/mod.rs`).
pub const GRAPH_CLASS_50BA775C: &str = "STU_50BA775C";
/// STU class `STU_523EE38D` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_523EE38D: &str = "STU_523EE38D";
/// STU class `STU_531AA630` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_531AA630: &str = "STU_531AA630";
/// STU class `STU_531AE5E5` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_531AE5E5: &str = "STU_531AE5E5";
/// STU class `STU_53F4CA65` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_53F4CA65: &str = "STU_53F4CA65";
/// STU class `STU_54414124` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_54414124: &str = "STU_54414124";
/// STU class `STU_545AB3B8` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_545AB3B8: &str = "STU_545AB3B8";
/// STU class `STU_54FEB21C` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_54FEB21C: &str = "STU_54FEB21C";
/// STU class `STU_555DD49F` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_555DD49F: &str = "STU_555DD49F";
/// STU class `STU_55F72184` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_55F72184: &str = "STU_55F72184";
/// STU class `STU_56DEE1BB` (first used in `script_init/vm/effects/motion_waves.rs`).
pub const EFFECT_CLASS_56DEE1BB: &str = "STU_56DEE1BB";
/// STU class `STU_5718C1F7` (first used in `script_init/vm/effects/kinematics_status.rs`).
pub const EFFECT_CLASS_5718C1F7: &str = "STU_5718C1F7";
/// STU class `STU_571CC72E` (first used in `script_init/shapes/mod.rs`).
pub const SHAPE_CLASS_571CC72E: &str = "STU_571CC72E";
/// STU class `STU_57BDCAB6` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_57BDCAB6: &str = "STU_57BDCAB6";
/// STU class `STU_588FF314` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_588FF314: &str = "STU_588FF314";
/// STU class `STU_58AA0A3B` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_58AA0A3B: &str = "STU_58AA0A3B";
/// STU class `STU_58E77FC5` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_58E77FC5: &str = "STU_58E77FC5";
/// STU class `STU_5AFB02C7` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_5AFB02C7: &str = "STU_5AFB02C7";
/// STU class `STU_5E75FF05` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_5E75FF05: &str = "STU_5E75FF05";
/// STU class `STU_5E805B5A` (first used in `script_init/vm/eval_routing.rs`).
pub const VM_CLASS_5E805B5A: &str = "STU_5E805B5A";
/// STU class `STU_5EAA04BB` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_5EAA04BB: &str = "STU_5EAA04BB";
/// STU class `STU_600E3C59` (first used in `script_init/vm/effects/mod.rs`).
pub const EFFECT_CLASS_600E3C59: &str = "STU_600E3C59";
/// STU class `STU_60146072` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_60146072: &str = "STU_60146072";
/// STU class `STU_61FE0F01` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_61FE0F01: &str = "STU_61FE0F01";
/// STU class `STU_621AF478` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_621AF478: &str = "STU_621AF478";
/// STU class `STU_631D36C3` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_631D36C3: &str = "STU_631D36C3";
/// STU class `STU_632B74B9` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_632B74B9: &str = "STU_632B74B9";
/// STU class `STU_6364CD4F` (first used in `script_init/vm/transitions.rs`).
pub const VM_CLASS_6364CD4F: &str = "STU_6364CD4F";
/// STU class `STU_63B7ADFD` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_63B7ADFD: &str = "STU_63B7ADFD";
/// STU class `STU_63D801B1` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_63D801B1: &str = "STU_63D801B1";
/// STU class `STU_6643BD32` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_6643BD32: &str = "STU_6643BD32";
/// STU class `STU_68883EAC` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_68883EAC: &str = "STU_68883EAC";
/// STU class `STU_6A6BBB8D` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_6A6BBB8D: &str = "STU_6A6BBB8D";
/// STU class `STU_6C7C71D8` (first used in `script_init/vm/effects/placement_cast.rs`).
pub const EFFECT_CLASS_6C7C71D8: &str = "STU_6C7C71D8";
/// STU class `STU_6CC90892` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_6CC90892: &str = "STU_6CC90892";
/// STU class `STU_6E18DEA0` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_6E18DEA0: &str = "STU_6E18DEA0";
/// STU class `STU_6E5C5F66` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_6E5C5F66: &str = "STU_6E5C5F66";
/// STU class `STU_6EDA44A7` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_6EDA44A7: &str = "STU_6EDA44A7";
/// STU class `STU_6FEE499E` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_6FEE499E: &str = "STU_6FEE499E";
/// STU class `STU_7042F028` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_7042F028: &str = "STU_7042F028";
/// STU class `STU_7106C356` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_7106C356: &str = "STU_7106C356";
/// STU class `STU_7197C080` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_7197C080: &str = "STU_7197C080";
/// STU class `STU_719E45B8` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_719E45B8: &str = "STU_719E45B8";
/// STU class `STU_71A87E92` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_71A87E92: &str = "STU_71A87E92";
/// STU class `STU_71FE9852` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_71FE9852: &str = "STU_71FE9852";
/// STU class `STU_724DFBC6` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_724DFBC6: &str = "STU_724DFBC6";
/// STU class `STU_73E1C5F0` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_73E1C5F0: &str = "STU_73E1C5F0";
/// STU class `STU_748FC65A` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_748FC65A: &str = "STU_748FC65A";
/// STU class `STU_74B41EA0` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_74B41EA0: &str = "STU_74B41EA0";
/// STU class `STU_757BBC46` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_757BBC46: &str = "STU_757BBC46";
/// STU class `STU_75C1D62C` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_75C1D62C: &str = "STU_75C1D62C";
/// STU class `STU_75D1C308` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_75D1C308: &str = "STU_75D1C308";
/// STU class `STU_7658FFA9` (first used in `script_graph/view_targets.rs`).
pub const GRAPH_CLASS_7658FFA9: &str = "STU_7658FFA9";
/// STU class `STU_76AF64F0` (first used in `runtime/target_tags.rs`).
pub const TARGET_TAG_MAP_ENTRY: &str = "STU_76AF64F0";
/// STU class `STU_76F3EAEF` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_76F3EAEF: &str = "STU_76F3EAEF";
/// STU class `STU_774760EA` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_774760EA: &str = "STU_774760EA";
/// STU class `STU_7757D403` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_7757D403: &str = "STU_7757D403";
/// STU class `STU_77990ED7` (first used in `script_init/vm/messaging.rs`).
pub const VM_CLASS_77990ED7: &str = "STU_77990ED7";
/// STU class `STU_783B4CF0` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_783B4CF0: &str = "STU_783B4CF0";
/// STU class `STU_798B41F4` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_798B41F4: &str = "STU_798B41F4";
/// STU class `STU_7B0DDB87` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_7B0DDB87: &str = "STU_7B0DDB87";
/// STU class `STU_7B9E8909` (first used in `script_init/vm/eval_routing.rs`).
pub const VM_CLASS_7B9E8909: &str = "STU_7B9E8909";
/// STU class `STU_7BE6D76D` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_7BE6D76D: &str = "STU_7BE6D76D";
/// STU class `STU_7C005F8F` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_7C005F8F: &str = "STU_7C005F8F";
/// STU class `STU_7CA2FBAF` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_7CA2FBAF: &str = "STU_7CA2FBAF";
/// STU class `STU_7CB2AE01` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_7CB2AE01: &str = "STU_7CB2AE01";
/// STU class `STU_7D71FDF3` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_7D71FDF3: &str = "STU_7D71FDF3";
/// STU class `STU_7DCA538E` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_7DCA538E: &str = "STU_7DCA538E";
/// STU class `STU_7DEB522D` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_7DEB522D: &str = "STU_7DEB522D";
/// STU class `STU_7E39EDFE` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_7E39EDFE: &str = "STU_7E39EDFE";
/// STU class `STU_7EBA8E5E` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_7EBA8E5E: &str = "STU_7EBA8E5E";
/// STU class `STU_7F6B4BDE` (first used in `script_init/shapes/mod.rs`).
pub const SHAPE_CLASS_7F6B4BDE: &str = "STU_7F6B4BDE";
/// STU class `STU_814D595E` (first used in `script_graph/store/mod.rs`).
pub const GRAPH_CLASS_814D595E: &str = "STU_814D595E";
/// STU class `STU_818FAE46` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_818FAE46: &str = "STU_818FAE46";
/// STU class `STU_81A9AB10` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_81A9AB10: &str = "STU_81A9AB10";
/// STU class `STU_821116A6` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_821116A6: &str = "STU_821116A6";
/// STU class `STU_85124386` (first used in `script_init/vm/effects/kinematics_status.rs`).
pub const EFFECT_CLASS_85124386: &str = "STU_85124386";
/// STU class `STU_8529C204` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_8529C204: &str = "STU_8529C204";
/// STU class `STU_85438EDF` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_85438EDF: &str = "STU_85438EDF";
/// STU class `STU_861D9015` (first used in `script_graph/store/catalog.rs`).
pub const GRAPH_CLASS_861D9015: &str = "STU_861D9015";
/// STU class `STU_87621906` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_87621906: &str = "STU_87621906";
/// STU class `STU_88687E54` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_88687E54: &str = "STU_88687E54";
/// STU class `STU_88DE7AD3` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_88DE7AD3: &str = "STU_88DE7AD3";
/// STU class `STU_8A491388` (first used in `script_expr/helpers.rs`).
pub const EXPR_CLASS_8A491388: &str = "STU_8A491388";
/// STU class `STU_8A7E9DA8` (first used in `script_init/vm/messaging.rs`).
pub const VM_CLASS_8A7E9DA8: &str = "STU_8A7E9DA8";
/// STU class `STU_8B4B379C` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_8B4B379C: &str = "STU_8B4B379C";
/// STU class `STU_8CBDD81C` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_8CBDD81C: &str = "STU_8CBDD81C";
/// STU class `STU_904BFCEC` (first used in `script_init/shapes/mod.rs`).
pub const SHAPE_CLASS_904BFCEC: &str = "STU_904BFCEC";
/// STU class `STU_90C3BCEA` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_90C3BCEA: &str = "STU_90C3BCEA";
/// STU class `STU_913C09E4` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_913C09E4: &str = "STU_913C09E4";
/// STU class `STU_918B3FA9` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_918B3FA9: &str = "STU_918B3FA9";
/// STU class `STU_91EF24A9` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_91EF24A9: &str = "STU_91EF24A9";
/// STU class `STU_91EFD5B1` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_91EFD5B1: &str = "STU_91EFD5B1";
/// STU class `STU_92CA44CC` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_92CA44CC: &str = "STU_92CA44CC";
/// STU class `STU_92ED01D0` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_92ED01D0: &str = "STU_92ED01D0";
/// STU class `STU_93088159` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_93088159: &str = "STU_93088159";
/// STU class `STU_93B8758C` (first used in `script_init/shapes/mod.rs`).
pub const SHAPE_CLASS_93B8758C: &str = "STU_93B8758C";
/// STU class `STU_93DCDDFD` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_93DCDDFD: &str = "STU_93DCDDFD";
/// STU class `STU_94771561` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_94771561: &str = "STU_94771561";
/// STU class `STU_94AED9DC` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_94AED9DC: &str = "STU_94AED9DC";
/// STU class `STU_94DAAA8C` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_94DAAA8C: &str = "STU_94DAAA8C";
/// STU class `STU_951CAB4C` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_951CAB4C: &str = "STU_951CAB4C";
/// STU class `STU_955C40AE` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_955C40AE: &str = "STU_955C40AE";
/// STU class `STU_95A10547` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_95A10547: &str = "STU_95A10547";
/// STU class `STU_96333BBE` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_96333BBE: &str = "STU_96333BBE";
/// STU class `STU_96F1DBCF` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_96F1DBCF: &str = "STU_96F1DBCF";
/// STU class `STU_97B1B3EC` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_97B1B3EC: &str = "STU_97B1B3EC";
/// STU class `STU_98DD1872` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_98DD1872: &str = "STU_98DD1872";
/// STU class `STU_98E9109B` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_98E9109B: &str = "STU_98E9109B";
/// STU class `STU_9932D728` (first used in `script_init/vm/effects/kinematics_status.rs`).
pub const EFFECT_CLASS_9932D728: &str = "STU_9932D728";
/// STU class `STU_9935FBC8` (first used in `script_init/shapes/mod.rs`).
pub const SHAPE_CLASS_9935FBC8: &str = "STU_9935FBC8";
/// STU class `STU_9B213168` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_9B213168: &str = "STU_9B213168";
/// STU class `STU_9B5656C5` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_9B5656C5: &str = "STU_9B5656C5";
/// STU class `STU_9B7648C3` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_9B7648C3: &str = "STU_9B7648C3";
/// STU class `STU_9C9A422A` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_9C9A422A: &str = "STU_9C9A422A";
/// STU class `STU_9D240539` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_9D240539: &str = "STU_9D240539";
/// STU class `STU_9D4A25D1` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_9D4A25D1: &str = "STU_9D4A25D1";
/// STU class `STU_9DB46B98` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_9DB46B98: &str = "STU_9DB46B98";
/// STU class `STU_9E9028E6` (first used in `script_graph.rs`).
pub const GRAPH_CLASS_9E9028E6: &str = "STU_9E9028E6";
/// STU class `STU_9F3FE778` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_9F3FE778: &str = "STU_9F3FE778";
/// STU class `STU_9FA47317` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_9FA47317: &str = "STU_9FA47317";
/// STU class `STU_A1353B54` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_A1353B54: &str = "STU_A1353B54";
/// STU class `STU_A1DF3B2D` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_A1DF3B2D: &str = "STU_A1DF3B2D";
/// STU class `STU_A2A35433` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_A2A35433: &str = "STU_A2A35433";
/// STU class `STU_A37A910D` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_A37A910D: &str = "STU_A37A910D";
/// STU class `STU_A4F22D6B` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_A4F22D6B: &str = "STU_A4F22D6B";
/// STU class `STU_A5B9EAAD` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_A5B9EAAD: &str = "STU_A5B9EAAD";
/// STU class `STU_A66E6E4B` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_A66E6E4B: &str = "STU_A66E6E4B";
/// STU class `STU_A6B80C63` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_A6B80C63: &str = "STU_A6B80C63";
/// STU class `STU_A753DC79` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_A753DC79: &str = "STU_A753DC79";
/// STU class `STU_A807207A` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_A807207A: &str = "STU_A807207A";
/// STU class `STU_A875CA49` (first used in `script_init/shapes/mod.rs`).
pub const SHAPE_CLASS_A875CA49: &str = "STU_A875CA49";
/// STU class `STU_A90C5991` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_A90C5991: &str = "STU_A90C5991";
/// STU class `STU_A97E6999` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_A97E6999: &str = "STU_A97E6999";
/// STU class `STU_A9C4FF83` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_A9C4FF83: &str = "STU_A9C4FF83";
/// STU class `STU_AB09B113` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_AB09B113: &str = "STU_AB09B113";
/// STU class `STU_ABB6C23E` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_ABB6C23E: &str = "STU_ABB6C23E";
/// STU class `STU_ABE57332` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_ABE57332: &str = "STU_ABE57332";
/// STU class `STU_ABEDF4B8` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_ABEDF4B8: &str = "STU_ABEDF4B8";
/// STU class `STU_AEBCA9BA` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_AEBCA9BA: &str = "STU_AEBCA9BA";
/// STU class `STU_AF1A4047` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_AF1A4047: &str = "STU_AF1A4047";
/// STU class `STU_AFBB59E9` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_AFBB59E9: &str = "STU_AFBB59E9";
/// STU class `STU_B113D362` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_B113D362: &str = "STU_B113D362";
/// STU class `STU_B17E88C9` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_B17E88C9: &str = "STU_B17E88C9";
/// STU class `STU_B40ACFBA` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_B40ACFBA: &str = "STU_B40ACFBA";
/// STU class `STU_B4CD94F4` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_B4CD94F4: &str = "STU_B4CD94F4";
/// STU class `STU_B591EBFE` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_B591EBFE: &str = "STU_B591EBFE";
/// STU class `STU_B5C87F3D` (first used in `script_init/vm/effects/kinematics_status.rs`).
pub const EFFECT_CLASS_B5C87F3D: &str = "STU_B5C87F3D";
/// STU class `STU_B61DA2A5` (first used in `script_graph/view_targets.rs`).
pub const GRAPH_CLASS_B61DA2A5: &str = "STU_B61DA2A5";
/// STU class `STU_B61E6681` (first used in `script_init/vm/effects/mod.rs`).
pub const EFFECT_CLASS_B61E6681: &str = "STU_B61E6681";
/// STU class `STU_B63ECEB8` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_B63ECEB8: &str = "STU_B63ECEB8";
/// STU class `STU_B6E3C77D` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_B6E3C77D: &str = "STU_B6E3C77D";
/// STU class `STU_B70476F3` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_B70476F3: &str = "STU_B70476F3";
/// STU class `STU_B7D2C9C0` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_B7D2C9C0: &str = "STU_B7D2C9C0";
/// STU class `STU_B8F4347B` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_B8F4347B: &str = "STU_B8F4347B";
/// STU class `STU_BA2FCDEB` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_BA2FCDEB: &str = "STU_BA2FCDEB";
/// STU class `STU_BA4C2296` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_BA4C2296: &str = "STU_BA4C2296";
/// STU class `STU_BC5E4622` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_BC5E4622: &str = "STU_BC5E4622";
/// STU class `STU_BD2D717B` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_BD2D717B: &str = "STU_BD2D717B";
/// STU class `STU_BD82DDBE` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_BD82DDBE: &str = "STU_BD82DDBE";
/// STU class `STU_BE0BD267` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_BE0BD267: &str = "STU_BE0BD267";
/// STU class `STU_BEDA850F` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_BEDA850F: &str = "STU_BEDA850F";
/// STU class `STU_BF916E6E` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_BF916E6E: &str = "STU_BF916E6E";
/// STU class `STU_C168636D` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_C168636D: &str = "STU_C168636D";
/// STU class `STU_C18969E1` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_C18969E1: &str = "STU_C18969E1";
/// STU class `STU_C1BA7545` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_C1BA7545: &str = "STU_C1BA7545";
/// STU class `STU_C1F83245` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_C1F83245: &str = "STU_C1F83245";
/// STU class `STU_C3CA88AA` (first used in `script_init/vm/effects/placement_cast.rs`).
pub const EFFECT_CLASS_C3CA88AA: &str = "STU_C3CA88AA";
/// STU class `STU_C5148EFE` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_C5148EFE: &str = "STU_C5148EFE";
/// STU class `STU_C537444C` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_C537444C: &str = "STU_C537444C";
/// STU class `STU_C5D842D8` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_C5D842D8: &str = "STU_C5D842D8";
/// STU class `STU_C61711C8` (first used in `script_init/vm/effects/motion_waves.rs`).
pub const EFFECT_CLASS_C61711C8: &str = "STU_C61711C8";
/// STU class `STU_C72FF969` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_C72FF969: &str = "STU_C72FF969";
/// STU class `STU_C76C63AF` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_C76C63AF: &str = "STU_C76C63AF";
/// STU class `STU_C817414F` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_C817414F: &str = "STU_C817414F";
/// STU class `STU_C8C4C20D` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_C8C4C20D: &str = "STU_C8C4C20D";
/// STU class `STU_CAE23847` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_CAE23847: &str = "STU_CAE23847";
/// STU class `STU_CB3CA9A2` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_CB3CA9A2: &str = "STU_CB3CA9A2";
/// STU class `STU_CB4905E9` (first used in `script_init/vm/effects/target_effects.rs`).
pub const EFFECT_CLASS_CB4905E9: &str = "STU_CB4905E9";
/// STU class `STU_CBF6FF14` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_CBF6FF14: &str = "STU_CBF6FF14";
/// STU class `STU_CC53F52B` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_CC53F52B: &str = "STU_CC53F52B";
/// STU class `STU_CC623180` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_CC623180: &str = "STU_CC623180";
/// STU class `STU_CD7F3617` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_CD7F3617: &str = "STU_CD7F3617";
/// STU class `STU_CEBDAF17` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_CEBDAF17: &str = "STU_CEBDAF17";
/// STU class `STU_CF8C7CC5` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_CF8C7CC5: &str = "STU_CF8C7CC5";
/// STU class `STU_CF950CB5` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_CF950CB5: &str = "STU_CF950CB5";
/// STU class `STU_CFA338CB` (first used in `script_init/vm/effects/mod.rs`).
pub const EFFECT_CLASS_CFA338CB: &str = "STU_CFA338CB";
/// STU class `STU_CFCE55DC` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_CFCE55DC: &str = "STU_CFCE55DC";
/// STU class `STU_D040C3EF` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_D040C3EF: &str = "STU_D040C3EF";
/// STU class `STU_D07EBF01` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_D07EBF01: &str = "STU_D07EBF01";
/// STU class `STU_D087B558` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_D087B558: &str = "STU_D087B558";
/// STU class `STU_D09BD154` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_D09BD154: &str = "STU_D09BD154";
/// STU class `STU_D0E0DA18` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_D0E0DA18: &str = "STU_D0E0DA18";
/// STU class `STU_D137ECA0` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_D137ECA0: &str = "STU_D137ECA0";
/// STU class `STU_D1BF5FA6` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_D1BF5FA6: &str = "STU_D1BF5FA6";
/// STU class `STU_D289FA32` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_D289FA32: &str = "STU_D289FA32";
/// STU class `STU_D32169F6` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_D32169F6: &str = "STU_D32169F6";
/// STU class `STU_D38D0035` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_D38D0035: &str = "STU_D38D0035";
/// STU class `STU_D52B9026` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_D52B9026: &str = "STU_D52B9026";
/// STU class `STU_D6EB7F8D` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_D6EB7F8D: &str = "STU_D6EB7F8D";
/// STU class `STU_D74BF5C8` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_D74BF5C8: &str = "STU_D74BF5C8";
/// STU class `STU_D74D4F47` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_D74D4F47: &str = "STU_D74D4F47";
/// STU class `STU_D7F9E1C3` (first used in `script_graph.rs`).
pub const GRAPH_CLASS_D7F9E1C3: &str = "STU_D7F9E1C3";
/// STU class `STU_D8196947` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_D8196947: &str = "STU_D8196947";
/// STU class `STU_D9843704` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_D9843704: &str = "STU_D9843704";
/// STU class `STU_DA54F8F7` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_DA54F8F7: &str = "STU_DA54F8F7";
/// STU class `STU_DA98CA6D` (first used in `script_init/shapes/mod.rs`).
pub const SHAPE_CLASS_DA98CA6D: &str = "STU_DA98CA6D";
/// STU class `STU_DADD0A1D` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_DADD0A1D: &str = "STU_DADD0A1D";
/// STU class `STU_DC33334B` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_DC33334B: &str = "STU_DC33334B";
/// STU class `STU_DC80F7E6` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_DC80F7E6: &str = "STU_DC80F7E6";
/// STU class `STU_DDA8672F` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_DDA8672F: &str = "STU_DDA8672F";
/// STU class `STU_DF7C7C63` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_DF7C7C63: &str = "STU_DF7C7C63";
/// STU class `STU_E0687628` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_E0687628: &str = "STU_E0687628";
/// STU class `STU_E0D2F3AA` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_E0D2F3AA: &str = "STU_E0D2F3AA";
/// STU class `STU_E13B30A8` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_E13B30A8: &str = "STU_E13B30A8";
/// STU class `STU_E2DB5B06` (first used in `script_init/vm/effects/kinematics_status.rs`).
pub const EFFECT_CLASS_E2DB5B06: &str = "STU_E2DB5B06";
/// STU class `STU_E3C424E1` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_E3C424E1: &str = "STU_E3C424E1";
/// STU class `STU_E3CEF6B9` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_E3CEF6B9: &str = "STU_E3CEF6B9";
/// STU class `STU_E4A30BCF` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_E4A30BCF: &str = "STU_E4A30BCF";
/// STU class `STU_E56BA8D8` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_E56BA8D8: &str = "STU_E56BA8D8";
/// STU class `STU_E5D454BA` (first used in `script_init/vm/effects/mod.rs`).
pub const EFFECT_CLASS_E5D454BA: &str = "STU_E5D454BA";
/// STU class `STU_E68F6FB0` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_E68F6FB0: &str = "STU_E68F6FB0";
/// STU class `STU_E7579408` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_E7579408: &str = "STU_E7579408";
/// STU class `STU_E834E718` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_E834E718: &str = "STU_E834E718";
/// STU class `STU_E88BA88B` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_E88BA88B: &str = "STU_E88BA88B";
/// STU class `STU_E8D976BE` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_E8D976BE: &str = "STU_E8D976BE";
/// STU class `STU_E9485CAF` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_E9485CAF: &str = "STU_E9485CAF";
/// STU class `STU_E95A9C77` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_E95A9C77: &str = "STU_E95A9C77";
/// STU class `STU_E9694EFD` (first used in `script_init/vm/nodes/mod.rs`).
pub const NODE_CLASS_E9694EFD: &str = "STU_E9694EFD";
/// STU class `STU_EACF8DFB` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_EACF8DFB: &str = "STU_EACF8DFB";
/// STU class `STU_EC4841E7` (first used in `script_init/vm/nodes/actions.rs`).
pub const NODE_CLASS_EC4841E7: &str = "STU_EC4841E7";
/// STU class `STU_ECAEE401` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_ECAEE401: &str = "STU_ECAEE401";
/// STU class `STU_EDA8D10B` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_EDA8D10B: &str = "STU_EDA8D10B";
/// STU class `STU_EF930FD7` (first used in `script_graph/charge_compatibility.rs`).
pub const GRAPH_CLASS_EF930FD7: &str = "STU_EF930FD7";
/// STU class `STU_F08E1453` (first used in `script_graph/store/catalog.rs`).
pub const GRAPH_CLASS_F08E1453: &str = "STU_F08E1453";
/// STU class `STU_F121C8C5` (first used in `script_init/vm/message_state.rs`).
pub const VM_CLASS_F121C8C5: &str = "STU_F121C8C5";
/// STU class `STU_F197CFBF` (first used in `script_init/vm/effects/motion_waves.rs`).
pub const EFFECT_CLASS_F197CFBF: &str = "STU_F197CFBF";
/// STU class `STU_F1C45C59` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_F1C45C59: &str = "STU_F1C45C59";
/// STU class `STU_F4876F8D` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_F4876F8D: &str = "STU_F4876F8D";
/// STU class `STU_F4BBA185` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_F4BBA185: &str = "STU_F4BBA185";
/// STU class `STU_F5A99B2A` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_F5A99B2A: &str = "STU_F5A99B2A";
/// STU class `STU_F7262B36` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_F7262B36: &str = "STU_F7262B36";
/// STU class `STU_F76C486C` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_F76C486C: &str = "STU_F76C486C";
/// STU class `STU_F7FD94F9` (first used in `script_expr/evaluator/mod.rs`).
pub const EXPR_CLASS_F7FD94F9: &str = "STU_F7FD94F9";
/// STU class `STU_F90D3CCC` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_F90D3CCC: &str = "STU_F90D3CCC";
/// STU class `STU_F9F1DB8A` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_F9F1DB8A: &str = "STU_F9F1DB8A";
/// STU class `STU_FAC489FF` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_FAC489FF: &str = "STU_FAC489FF";
/// STU class `STU_FC16FF45` (first used in `script_init/vm/nodes/begin_state.rs`).
pub const STATE_CLASS_FC16FF45: &str = "STU_FC16FF45";
/// STU class `STU_FDBB0B67` (first used in `script_expr/evaluator/config_vars.rs`).
pub const EXPR_CLASS_FDBB0B67: &str = "STU_FDBB0B67";
/// STU class `STU_FEDD683C` (first used in `script_init/shapes/predicates.rs`).
pub const SHAPE_CLASS_FEDD683C: &str = "STU_FEDD683C";
