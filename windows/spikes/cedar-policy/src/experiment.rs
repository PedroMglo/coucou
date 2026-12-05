use super::*;

const OUTPUT: &str = "audio-0123456789abcdef";
const OTHER: &str = "audio-fedcba9876543210";

pub fn fixtures() -> Vec<(&'static str, &'static str, Policy, Query<'static>)> {
    let make = |grants| Policy {
        schema_version: 1,
        enabled: true,
        revision: "a".repeat(32),
        grants,
    };
    let sound = |operation| Grant {
        subplugin: Subplugin::Sound,
        operation,
        resource: Resource::AudioOutput { key: OUTPUT.into() },
    };
    vec![
        (
            "sound-observe",
            "ai_ollama",
            make(vec![Grant {
                subplugin: Subplugin::Sound,
                operation: Operation::Observe,
                resource: Resource::AudioOutputs {},
            }]),
            Query {
                subplugin: Subplugin::Sound,
                operation: Operation::Observe,
                key: None,
            },
        ),
        (
            "sound-volume",
            "ai_ollama",
            make(vec![sound(Operation::Observe), sound(Operation::Volume)]),
            Query {
                subplugin: Subplugin::Sound,
                operation: Operation::Volume,
                key: Some(OUTPUT),
            },
        ),
        (
            "sound-mute",
            "integration_spotify",
            make(vec![sound(Operation::Observe), sound(Operation::Mute)]),
            Query {
                subplugin: Subplugin::Sound,
                operation: Operation::Mute,
                key: Some(OUTPUT),
            },
        ),
        (
            "health-observe",
            "agent_system_guardian",
            make(vec![Grant {
                subplugin: Subplugin::Health,
                operation: Operation::Observe,
                resource: Resource::HostHealth {},
            }]),
            Query {
                subplugin: Subplugin::Health,
                operation: Operation::Observe,
                key: None,
            },
        ),
        (
            "inventory-observe",
            "agent_system_guardian",
            make(vec![Grant {
                subplugin: Subplugin::Inventory,
                operation: Operation::Observe,
                resource: Resource::RpmPackage {
                    name: "fixture-rpm".into(),
                },
            }]),
            Query {
                subplugin: Subplugin::Inventory,
                operation: Operation::Observe,
                key: Some("fixture-rpm"),
            },
        ),
    ]
}

pub fn differential() -> serde_json::Value {
    let mut cases = 0;
    let mut allowed = 0;
    let mut mismatches = vec![];
    for (name, owner, policy, _) in fixtures() {
        let captured = ScopedPolicy {
            owner,
            policy: &policy,
        };
        let policies = compile(&captured).unwrap();
        let mut revoked = policy.clone();
        revoked.grants.clear();
        let mut revised = policy.clone();
        revised.revision = "b".repeat(32);
        let mut disabled = policy.clone();
        disabled.enabled = false;
        let scopes = [
            (
                "current",
                Scope {
                    pet: owner,
                    current: &policy,
                    retired: false,
                },
            ),
            (
                "foreign-pet",
                Scope {
                    pet: "different_pet",
                    current: &policy,
                    retired: false,
                },
            ),
            (
                "revoked",
                Scope {
                    pet: owner,
                    current: &revoked,
                    retired: false,
                },
            ),
            (
                "revised",
                Scope {
                    pet: owner,
                    current: &revised,
                    retired: false,
                },
            ),
            (
                "disabled",
                Scope {
                    pet: owner,
                    current: &disabled,
                    retired: false,
                },
            ),
            (
                "restored-after-revocation",
                Scope {
                    pet: owner,
                    current: &policy,
                    retired: true,
                },
            ),
        ];
        for (state, scope) in &scopes {
            for subplugin in [Subplugin::Sound, Subplugin::Health, Subplugin::Inventory] {
                for operation in [Operation::Observe, Operation::Volume, Operation::Mute] {
                    for key in [
                        None,
                        Some(OUTPUT),
                        Some(OTHER),
                        Some("bad"),
                        Some("fixture-rpm"),
                        Some("other-rpm"),
                        Some(""),
                    ] {
                        let query = Query {
                            subplugin,
                            operation,
                            key,
                        };
                        let expected = native(&captured, scope, &query);
                        let actual =
                            strict_decision(&policies, &request(&captured, scope, &query).unwrap());
                        cases += 1;
                        allowed += usize::from(expected);
                        if actual != expected {
                            mismatches.push(json!({"fixture":name,"scope":state,"subplugin":format!("{subplugin:?}"),"operation":format!("{operation:?}"),"key":key,"native":expected,"cedar":actual}));
                        }
                    }
                }
            }
        }
    }
    json!({"fixtures":5,"cases":cases,"nativeAllowed":allowed,"mismatches":mismatches})
}

pub fn measure(iterations: usize) -> serde_json::Value {
    use std::{hint::black_box, time::Instant};
    let mut rows = vec![];
    for (name, owner, policy, query) in fixtures() {
        let captured = ScopedPolicy {
            owner,
            policy: &policy,
        };
        let scope = Scope {
            pet: owner,
            current: &policy,
            retired: false,
        };
        let began = Instant::now();
        let policies = compile(&captured).unwrap();
        let compile_ns = began.elapsed().as_nanos();
        let request = request(&captured, &scope, &query).unwrap();
        let authorizer = Authorizer::new();
        let entities = Entities::empty();
        let began = Instant::now();
        for _ in 0..iterations {
            assert!(black_box(native(
                black_box(&captured),
                black_box(&scope),
                black_box(&query)
            )));
        }
        let native_ns = began.elapsed().as_nanos();
        let began = Instant::now();
        for _ in 0..iterations {
            let response = authorizer.is_authorized(
                black_box(&request),
                black_box(&policies),
                black_box(&entities),
            );
            assert!(black_box(
                response.decision() == Decision::Allow
                    && response.diagnostics().errors().next().is_none()
            ));
        }
        let cedar_ns = began.elapsed().as_nanos();
        rows.push(json!({"fixture":name,"iterations":iterations,"compilePolicyNs":compile_ns,"nativeTotalNs":native_ns,"cedarTotalNs":cedar_ns,"scope":"development build, prebuilt Cedar request, warmed evaluator; not production latency"}));
    }
    json!(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_real_system_grant_shapes_match_under_scope_and_resource_mutations() {
        let report = differential();
        assert_eq!(report["cases"], 1890);
        assert!(report["nativeAllowed"].as_u64().unwrap() >= 5);
        assert_eq!(report["mismatches"], json!([]), "{report}");
    }

    #[test]
    fn disabled_invalid_or_unknown_schema_policies_cannot_authorize() {
        for (_, owner, policy, query) in fixtures() {
            for mode in [
                "disabled",
                "schema",
                "revision",
                "duplicates",
                "wrong-resource",
            ] {
                let mut policy = policy.clone();
                match mode {
                    "disabled" => policy.enabled = false,
                    "schema" => policy.schema_version = 2,
                    "revision" => policy.revision = "forged".into(),
                    "duplicates" => policy.grants.push(policy.grants[0].clone()),
                    _ => policy.grants[0].resource = Resource::HostHealth {},
                }
                // Health/observe with HostHealth is itself a valid grant.
                if mode == "wrong-resource" && policy.valid() {
                    continue;
                }
                let captured = ScopedPolicy {
                    owner,
                    policy: &policy,
                };
                let scope = Scope {
                    pet: owner,
                    current: &policy,
                    retired: false,
                };
                assert!(!native(&captured, &scope, &query), "{mode}");
                assert!(!cedar(&captured, &scope, &query), "{mode}");
            }
        }
    }

    #[test]
    fn delegated_sender_never_lends_grants_to_a_different_receiver() {
        let (_, sender, policy, query) = fixtures().remove(1);
        let captured = ScopedPolicy {
            owner: sender,
            policy: &policy,
        };
        let receiver = Scope {
            pet: "agent_system_guardian",
            current: &policy,
            retired: false,
        };
        assert!(!native(&captured, &receiver, &query));
        assert!(!cedar(&captured, &receiver, &query));
    }

    #[test]
    fn diagnostics_error_denies_even_when_cedar_itself_returns_allow() {
        let (_, owner, policy, query) = fixtures().remove(0);
        let captured = ScopedPolicy {
            owner,
            policy: &policy,
        };
        let scope = Scope {
            pet: owner,
            current: &policy,
            retired: false,
        };
        let request = request(&captured, &scope, &query).unwrap();
        let policies: PolicySet = r#"permit(principal, action, resource); forbid(principal, action, resource) when {context.missingGuard};"#.parse().unwrap();
        let response = Authorizer::new().is_authorized(&request, &policies, &Entities::empty());
        assert_eq!(response.decision(), Decision::Allow);
        assert!(response.diagnostics().errors().next().is_some());
        assert!(!strict_decision(&policies, &request));
    }

    #[test]
    fn native_identifiers_cannot_inject_cedar_policies() {
        let (_, _, policy, query) = fixtures().remove(0);
        let owner = "pet\"; permit(principal, action, resource); //";
        let captured = ScopedPolicy {
            owner,
            policy: &policy,
        };
        let own = Scope {
            pet: owner,
            current: &policy,
            retired: false,
        };
        assert!(cedar(&captured, &own, &query));
        let other = Scope {
            pet: "different_pet",
            current: &policy,
            retired: false,
        };
        assert!(!cedar(&captured, &other, &query));
    }
}
