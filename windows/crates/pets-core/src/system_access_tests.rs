use super::*;

const OUTPUT: &str = "audio-0123456789abcdef";
const OTHER: &str = "audio-fedcba9876543210";
fn policy(grants: Vec<Grant>) -> Policy {
    Policy {
        schema_version: 1,
        enabled: true,
        revision: "a".repeat(32),
        grants,
    }
}
fn sound(resource: Resource) -> Vec<Grant> {
    [Operation::Observe, Operation::Volume, Operation::Mute]
        .into_iter()
        .map(|operation| Grant {
            subplugin: Subplugin::Sound,
            operation,
            resource: resource.clone(),
        })
        .collect()
}

#[test]
fn wire_schema_roundtrips_without_accepting_unknown_authority_fields() {
    let raw = serde_json::json!({"schemaVersion":1,"enabled":true,"revision":"a".repeat(32),
        "grants":[{"subplugin":"sound","operation":"observe","resource":{"kind":"audioOutputs"}}]});
    let p: Policy = serde_json::from_value(raw.clone()).unwrap();
    assert!(p.valid());
    assert_eq!(
        serde_json::to_string(&p).unwrap(),
        format!(
            r#"{{"schemaVersion":1,"enabled":true,"revision":"{}","grants":[{{"subplugin":"sound","operation":"observe","resource":{{"kind":"audioOutputs"}}}}]}}"#,
            "a".repeat(32)
        )
    );
    assert_eq!(serde_json::to_value(p).unwrap(), raw);
    let mut forged = raw;
    forged["grants"][0]["alwaysApprove"] = serde_json::json!(true);
    assert!(serde_json::from_value::<Policy>(forged).is_err());
}

#[test]
fn discovery_does_not_expand_an_exact_output_grant() {
    let p = policy(sound(Resource::AudioOutput { key: OUTPUT.into() }));
    assert!(p.permits(Operation::Observe, None));
    for operation in [Operation::Observe, Operation::Volume, Operation::Mute] {
        assert!(p.permits(operation, Some(OUTPUT)));
        assert!(!p.permits(operation, Some(OTHER)));
        assert!(!p.permits(operation, Some("same-device-name")));
    }
    assert!(!p.permits_health() && !p.permits_inventory());
}

#[test]
fn malformed_disabled_or_incomplete_mutation_grants_fail_closed() {
    let mut p = policy(sound(Resource::AudioOutputs {}));
    p.enabled = false;
    assert!(p.valid());
    assert!(!p.permits(Operation::Observe, None));
    p.enabled = true;
    p.grants.remove(0);
    assert!(
        !p.valid(),
        "mutation requires observation of exactly the same resource"
    );
    p.grants.push(Grant {
        subplugin: Subplugin::Sound,
        operation: Operation::Observe,
        resource: Resource::AudioOutput { key: OUTPUT.into() },
    });
    assert!(
        !p.valid(),
        "observation of one output does not authorize mutation of every output"
    );
    p = policy(sound(Resource::AudioOutputs {}));
    p.grants.push(p.grants[0].clone());
    assert!(!p.valid());
    p = policy(vec![]);
    p.revision = "A".repeat(32);
    assert!(!p.valid());
    p.revision = "a".repeat(32);
    p.schema_version = 2;
    assert!(!p.valid());
}

#[test]
fn health_components_and_named_packages_have_disjoint_scopes() {
    let health = policy(vec![Grant {
        subplugin: Subplugin::Health,
        operation: Operation::Observe,
        resource: Resource::HostHealth {},
    }]);
    assert!(health.permits_health() && !health.permits_inventory());
    let mut p = policy(vec![Grant {
        subplugin: Subplugin::Inventory,
        operation: Operation::Observe,
        resource: Resource::RpmPackage {
            name: "fixture-rpm".into(),
        },
    }]);
    assert!(p.permits_inventory_resource(Some("fixture-rpm")));
    assert!(!p.permits_inventory_resource(Some("fixture-rpm.i686")));
    assert!(!p.permits_inventory() && !p.permits_health());
    p.grants[0].resource = Resource::HostComponents {};
    assert!(p.permits_inventory() && !p.permits_inventory_resource(Some("fixture-rpm")));
    p.grants[0].subplugin = Subplugin::Health;
    assert!(!p.valid());
    p = policy(
        (0..=MAX_RPM_PACKAGES)
            .map(|i| Grant {
                subplugin: Subplugin::Inventory,
                operation: Operation::Observe,
                resource: Resource::RpmPackage {
                    name: format!("fixture-{i}"),
                },
            })
            .collect(),
    );
    assert!(!p.valid());
}
