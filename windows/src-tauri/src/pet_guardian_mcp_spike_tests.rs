//! #80: a local in-process MCP session with the existing Guardian probes and grants.
use super::{Captured, Fixture, Grant, Operation, Resource, Subplugin};
use crate::{
    pet_health::task as health, pet_host_inventory as inventory, pet_host_packages as rpm,
};
use rmcp::{
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ErrorData, ListToolsResult,
        PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
    },
    service::{RequestContext, RoleServer},
    ServerHandler, ServiceExt,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

const GUARDIAN: &str = "agent_system_guardian";
const PACKAGE: &str = "rpm";
const HEALTH: &str = "guardian_health";
const INVENTORY: &str = "guardian_host_inventory";
const RPM: &str = "guardian_rpm_package";

struct Session {
    pet: String,
    host: health::Host,
    health: Option<Arc<Captured>>,
    inventory: Option<Arc<Captured>>,
    rpm: Option<Arc<Captured>>,
}

impl Session {
    fn capture(fixture: &Fixture, pet: &str) -> Self {
        Self {
            pet: pet.into(),
            host: health::Host::capture().unwrap(),
            health: Captured::fixture_health(&fixture.file, pet)
                .ok()
                .map(Arc::new),
            inventory: Captured::fixture_inventory(&fixture.file, pet)
                .ok()
                .map(Arc::new),
            rpm: Captured::fixture_inventory_resource(&fixture.file, pet, Some(PACKAGE))
                .ok()
                .map(Arc::new),
        }
    }
}

fn probe_result<T: Serialize>(result: Result<T, String>) -> Result<Value, ErrorData> {
    let output =
        result.map_err(|_| ErrorData::internal_error("Guardian probe unavailable", None))?;
    serde_json::to_value(output)
        .map_err(|_| ErrorData::internal_error("Invalid Guardian evidence", None))
}

impl ServerHandler for Session {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let empty = json!({"type": "object", "additionalProperties": false});
        let package = json!({
            "type": "object", "additionalProperties": false, "required": ["name"],
            "properties": {"name": {"type": "string", "const": PACKAGE}},
        });
        let tools = [
            (
                HEALTH,
                "Observe bounded host health counters",
                &self.health,
                &empty,
            ),
            (
                INVENTORY,
                "Observe distribution and running kernel",
                &self.inventory,
                &empty,
            ),
            (RPM, "Observe the reviewed RPM package", &self.rpm, &package),
        ]
        .into_iter()
        .filter(|(_, _, grant, _)| grant.as_ref().is_some_and(|scope| scope.check().is_ok()))
        .map(|(name, summary, _, schema)| {
            Tool::new(name, summary, Arc::new(schema.as_object().unwrap().clone()))
                .with_annotations(ToolAnnotations::from_raw(
                    None,
                    Some(true),
                    Some(false),
                    Some(true),
                    Some(false),
                ))
        })
        .collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let name = request.name.into_owned();
        let args = request.arguments.unwrap_or_default();
        let captured = match name.as_str() {
            HEALTH if args.is_empty() => &self.health,
            INVENTORY if args.is_empty() => &self.inventory,
            RPM if args.len() == 1 && args.get("name").and_then(Value::as_str) == Some(PACKAGE) => {
                &self.rpm
            }
            _ => {
                return Err(ErrorData::invalid_params(
                    "Unknown tool or unreviewed arguments",
                    None,
                ))
            }
        };
        let denied = || ErrorData::invalid_params("Guardian grant unavailable or revoked", None);
        let scope = captured.as_ref().ok_or_else(denied)?.clone();
        scope.check().map_err(|_| denied())?;
        let (pet, host, cancellation, worker_scope) = (
            self.pet.clone(),
            self.host.clone(),
            context.ct.clone(),
            scope.clone(),
        );
        let value = tokio::task::spawn_blocking(move || {
            let current = || !cancellation.is_cancelled() && worker_scope.check().is_ok();
            if name == HEALTH {
                return probe_result(health::sample(
                    &health::Binding {
                        schema_version: 1,
                        kind: health::Kind::SystemHostHealth,
                        pet_id: pet,
                        host,
                        grant_revision: worker_scope.revision().into(),
                    },
                    &current,
                ));
            }
            let is_rpm = name == RPM;
            let binding = inventory::Binding {
                schema_version: 1,
                kind: if is_rpm {
                    inventory::Kind::SystemRpmInventory
                } else {
                    inventory::Kind::SystemHostInventory
                },
                pet_id: pet,
                host,
                grant_revision: worker_scope.revision().into(),
                rpm_package: is_rpm.then(|| PACKAGE.to_string()),
            };
            if is_rpm {
                probe_result(rpm::sample(&binding, &current))
            } else {
                probe_result(inventory::sample(&binding, &current))
            }
        })
        .await
        .map_err(|_| ErrorData::internal_error("Guardian worker failed", None))??;
        if context.ct.is_cancelled()
            || scope.check().is_err()
            || health::Host::capture().as_ref() != Ok(&self.host)
        {
            return Err(denied());
        }
        Ok(CallToolResult::structured(value).into())
    }
}

fn grant(subplugin: Subplugin, resource: Resource) -> Grant {
    Grant {
        subplugin,
        operation: Operation::Observe,
        resource,
    }
}

fn args(name: &str, data: Value) -> CallToolRequestParams {
    CallToolRequestParams::new(name.to_owned()).with_arguments(data.as_object().unwrap().clone())
}

#[tokio::test]
#[ignore = "requires Fedora RPM and runs live read-only Guardian probes in a private profile"]
async fn guardian_mcp_native_probes_keep_exact_grants_and_stop_with_the_session() {
    tokio::time::timeout(Duration::from_secs(15), async {
        let fixture = Fixture::new();
        let health_grant = grant(Subplugin::Health, Resource::HostHealth {});
        let grants = vec![
            health_grant.clone(),
            grant(Subplugin::Inventory, Resource::HostComponents {}),
            grant(
                Subplugin::Inventory,
                Resource::RpmPackage {
                    name: PACKAGE.into(),
                },
            ),
        ];
        fixture.set(GUARDIAN, grants.clone());
        fixture.set("ai_ollama", vec![health_grant]);
        let own_scope = Captured::fixture_health(&fixture.file, "ai_ollama").unwrap();
        let current = fixture.doc().config.pets[GUARDIAN]
            .system_access
            .as_ref()
            .unwrap()
            .revision
            .clone();
        let (server_io, client_io) = tokio::io::duplex(16 * 1024);
        let (server, client) = tokio::join!(
            Session::capture(&fixture, GUARDIAN).serve(server_io),
            ().serve(client_io)
        );
        let server = server.unwrap();
        let client = client.unwrap();
        let listed = client.list_tools(None).await.unwrap().tools;
        assert_eq!(
            listed
                .iter()
                .map(|tool| tool.name.as_ref())
                .collect::<Vec<_>>(),
            [HEALTH, INVENTORY, RPM]
        );

        for (name, payload) in [
            (HEALTH, json!({})),
            (INVENTORY, json!({})),
            (RPM, json!({"name": PACKAGE})),
        ] {
            let result = client.call_tool(args(name, payload)).await.unwrap();
            assert_ne!(result.is_error, Some(true));
            let value = result.structured_content.unwrap();
            assert_eq!(value["petId"], GUARDIAN);
            assert_eq!(value["grantRevision"], current);
            match name {
                HEALTH => assert!(value["memory"].is_object() && value["uptime"].is_object()),
                INVENTORY => assert_eq!(value["distribution"]["available"], true),
                RPM => assert_eq!(value["complete"], true),
                _ => unreachable!(),
            }
        }
        assert!(client
            .call_tool(args(RPM, json!({"name": "another-package"})))
            .await
            .is_err());
        assert!(client
            .call_tool(args(HEALTH, json!({"petId": "ai_ollama"})))
            .await
            .is_err());
        assert!(client
            .call_tool(CallToolRequestParams::new("shell"))
            .await
            .is_err());

        fixture.set(GUARDIAN, vec![]);
        assert!(client.list_tools(None).await.unwrap().tools.is_empty());
        for (name, payload) in [
            (HEALTH, json!({})),
            (INVENTORY, json!({})),
            (RPM, json!({"name": PACKAGE})),
        ] {
            assert!(client.call_tool(args(name, payload)).await.is_err());
        }
        assert!(own_scope.check().is_ok());
        fixture.set(GUARDIAN, grants);
        assert!(client
            .call_tool(CallToolRequestParams::new(HEALTH))
            .await
            .is_err());
        client.cancel().await.unwrap();
        server.cancel().await.unwrap();
    })
    .await
    .unwrap();
}
