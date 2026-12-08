# ADR 0011 — Guardian tools over an in-process MCP session

Status: proposed · Issues: #80, #110

## Context

The Guardian already has bounded native probes for health, host components and
reviewed RPM packages. Each probe checks the scope and host across collection
and returns observations. The existing per-pet System grant is specific to the
resource and revision. MCP tool discovery and caller input convey no authority.

## Decision

Use an in-process rmcp client and server to evaluate the protocol in a Linux
test. Connect both ends to a Tokio duplex stream. Exercise the three native
probes with the existing grant capture and a generated private profile. The
session captures its pet identity, host and grants before initializing the
transport. Requests may select one offered tool and, for RPM, the reviewed
package. They cannot select a pet, profile, arbitrary command or filesystem
path.

The test session filters tool discovery through the captured grants. It checks
authority again at the call boundary, in the native probe and before returning
a result. Revocation observed in the session retires its capture permanently.
A new grant requires a new capture with the new revision. Closing the
connection joins the client and server tasks.

Keep rmcp as a Linux dev dependency for the experiment. Keep reconciliation
and execution of persistent host changes in sysworkspace. Any production
integration follows #110's probe port and shared read contract and needs a
native caller binding for each supported origin. The test session consumes no
ProviderModel or TaskRuntime permissions.

## Verification

The native test exercises MCP discovery and calls, exact RPM and pet scope,
revocation without transfer, and teardown. The transport is memory-only and
the MCP server runs inside the existing test process. The existing RPM probe
uses its bounded, short-lived query helper. See
[the Fedora receipt](../evidence/m4-guardian-mcp/receipt.json).

[rmcp 3.12.1 API](https://docs.rs/rmcp/3.12.1/rmcp/)
