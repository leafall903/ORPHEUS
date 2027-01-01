use super::*;
use crate::{
    game_content::MapCatalog,
    game_parameters::{CLIENT_GAME_MESSAGE, PICK_HERO},
    pvp_mode::CustomModeRules,
    scene_assets::SceneAssets,
    script_wire::Value as ScriptValue,
};
use orpheus_content::SettingRow;

fn fixture_guid(value: &serde_json::Value) -> u64 {
    u64::from_str_radix(value.as_str().unwrap(), 16).unwrap()
}

fn receive_until(
    client: &mut Client,
    schemas: &Schemas,
    mut ready: impl FnMut(WorldRecord) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let packet = client.receive();
        if client.window.accept(packet.seq) {
            let done = world_records(schemas, &packet).into_iter().any(&mut ready);
            client.send(ACK, Vec::new());
            if done {
                return;
            }
        }
        assert!(Instant::now() < deadline, "waiting for encounter delivery");
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires candidate 104319 presets, encounter graphs, and collision"]
fn custom_encounter_uses_authored_rules_and_one_room_clock() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/behavior/custom-encounter-start-v1.json"
    ))
    .unwrap();
    let map_guid = fixture_guid(&contract["map"]);
    let mode = fixture_guid(&contract["mode"]);
    let team_sizes: Vec<u8> = serde_json::from_value(contract["teams"].clone()).unwrap();
    let runtime = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let data = runtime.join("data");
    let assets = SceneAssets::load(runtime).unwrap();
    let maps = MapCatalog::load(data.join("game_maps_174.json")).unwrap();
    let schemas = Arc::new(Schemas::load(data.join("game_schemas_174.json")).unwrap());
    let mut server = GameService::bind(local(), Arc::clone(&schemas)).unwrap();
    let roster = &contract["ready_roster"];
    let countdown_started = || {
        server
            .debug_snapshot()
            .unwrap()
            .rooms
            .into_iter()
            .find_map(|room| room.encounter)
            .unwrap()
            .countdown_started
    };

    for case in contract["cases"].as_array().unwrap() {
        let mut map = maps
            .game_map(map_guid, mode, "Encounter fixture", false, &team_sizes)
            .unwrap();
        map.preset_guid = fixture_guid(&case["preset"]);
        let rules = CustomModeRules {
            map_overrides: case["override"]
                .as_u64()
                .map(|raw| SettingRow {
                    id: 6751,
                    value_type: 3,
                    raw: raw as u32,
                })
                .into_iter()
                .collect(),
            mode_overrides: Vec::new(),
        };
        assert!(assets.supports_custom_encounter(mode));
        let scene = assets.prepare_custom_room(map, 0, &rules).unwrap();
        let snapshot = scene.encounter_snapshot().unwrap();
        assert_eq!(
            snapshot.variables[&6751],
            ScriptValue::Asset(fixture_guid(&case["difficulty"]))
        );
        assert_eq!(
            snapshot.variables[&9948],
            ScriptValue::Integer(case["tier"].as_i64().unwrap())
        );
        assert_eq!(
            snapshot.variables[&11386],
            ScriptValue::Bool(case["endless"].as_bool().unwrap())
        );
        if !case["endless"].as_bool().unwrap() {
            continue;
        }
        let participants = [0, 1]
            .into_iter()
            .map(|slot| {
                let mut info = player().pop().unwrap();
                info.name = format!("Encounter fixture {slot}");
                (info, PlayerCard::default(), Some(slot))
            })
            .collect();
        let gate_entity = scene.junkenstein_gate().unwrap().entity;
        let tickets = server.open_prepared(MATCH, scene, participants).unwrap();
        assert_ne!(tickets[0].conn, tickets[1].conn);
        let mut clients: Vec<_> = tickets
            .iter()
            .map(|ticket| Client::new(server.local_addr(), ticket))
            .collect();
        for client in &mut clients {
            client.handshake();
            let load = client.receive();
            assert!(client.window.accept(load.seq));
            let messages = messages(&schemas, &load);
            assert_eq!(messages[0].message.id, 20300);
            assert_eq!(
                messages[0].message.fields[&0x4a8],
                Value::Unsigned(map_guid)
            );
            let loaded = encode(&schemas, 21602, &Fields::new()).unwrap();
            let mut payload = BitWriter::new();
            write_channel(&mut payload, &[(0, loaded)], &[]).unwrap();
            client.send(ACK, payload.into_bytes());
        }
        for (seat, client) in clients.iter_mut().enumerate() {
            let mut gate = false;
            let mut baseline = false;
            let mut controller = false;
            receive_until(client, &schemas, |record| {
                gate |= record.entity == gate_entity && record.is_create();
                baseline |= record.entity == GAME_MODE_ENTITY
                    && record.script.as_ref().is_some_and(|frame| frame.first == 0);
                controller |= record.entity == player_entity(seat) && record.script.is_some();
                gate && baseline && controller
            });
        }
        for (seat, client) in clients.iter_mut().enumerate() {
            let owner = player_entity(seat);
            let hero = fixture_guid(&roster["heroes"][seat]);
            let pick = encode(
                &schemas,
                CLIENT_GAME_MESSAGE,
                &Fields::from([
                    (
                        0x78,
                        Value::Struct(Fields::from([(0, Value::Unsigned(u64::from(owner)))])),
                    ),
                    (0x80, Value::Blob(hero.to_le_bytes().to_vec())),
                    (0xa8, Value::Unsigned(PICK_HERO)),
                    (0xb0, Value::Signed(3)),
                ]),
            )
            .unwrap();
            let mut payload = BitWriter::new();
            write_channel(&mut payload, &[(1, pick)], &[]).unwrap();
            client.send(ACK, payload.into_bytes());
            receive_until(client, &schemas, |record| {
                record.entity == (owner | 1) && record.is_create()
            });
            if seat == 0 {
                assert_eq!(
                    countdown_started(),
                    roster["countdown_after_first_selection"].as_bool().unwrap()
                );
            }
        }
        let [minimum, maximum]: [f32; 2] =
            serde_json::from_value(roster["countdown_range"].clone()).unwrap();
        for client in &mut clients {
            receive_until(client, &schemas, |record| {
                let Some(frame) = record
                    .script
                    .filter(|frame| record.entity == GAME_MODE_ENTITY && frame.first != 0)
                else {
                    return false;
                };
                let mut bits = frame.bits();
                if bits.bits(2).ok() != Some(0)
                    || bits.w_u16().ok() != Some(2)
                    || bits.bits(2).ok() != Some(0)
                    || bits.w_u16().ok() != Some(0)
                    || bits.bit().ok() != Some(true)
                    || bits.w_var().ok() != Some(1303)
                {
                    return false;
                }
                let value = match bits.bits(4).unwrap() {
                    5 => bits.bits(4).unwrap() as f32,
                    8 => bits.f32().unwrap(),
                    _ => return false,
                };
                (minimum..=maximum).contains(&value)
            });
        }
        assert_eq!(
            countdown_started(),
            roster["countdown_after_both_selections"].as_bool().unwrap()
        );
    }
    server.stop().unwrap();
}
