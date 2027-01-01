use super::*;

#[test]
fn projectile_script_closure_includes_nonpersistent_weapon_volley_entities() {
    let raw = include_str!("../../../../../fixtures/behavior/projectile-script-closure-v1.json");
    let doc: Json = serde_json::from_str(raw).expect("valid fixture json");
    let projectile = doc["input"]["projectile"].as_str().unwrap();
    assert_eq!(doc["input"]["persistent"].as_bool(), Some(false));
    assert_eq!(
        doc["expected"]["include_nonpersistent_script"].as_bool(),
        Some(true)
    );

    let graph = json!({
        "nodes": [{
            "class": "STUStatescriptStateWeaponVolley",
            "fields": {
                "m_55E8761C": {
                    "m_147777B3": { "$": "STUConfigVarBool", "m_value": 0 }
                },
                "m_projectileEntity": {
                    "m_entityDef": { "$": "STU_8556841E", "m_entityDef": projectile }
                }
            }
        }]
    });
    let extracted = persistent_entities_in_graphs([&graph].into_iter());
    assert!(extracted.contains(projectile));
}
