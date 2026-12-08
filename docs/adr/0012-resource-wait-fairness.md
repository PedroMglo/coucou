# ADR 0012 — Use the same exclusions for occupied and queued resources

Status: proposed · Issue: #26

## Decision

A request conflicts with work using the same provider or the same resolved
physical resource. Apply this relation both to occupied slots and to the
waiting queue. A deterministic request and inference for the same provider
share this exclusion even if they have distinct resource keys.

A background request acquires an available slot when it is the oldest live
waiter that conflicts on either key. Interactive work keeps the existing limit
of three bypasses for each affected queue head. If the provider and physical
resource have distinct heads, one interactive start spends one bypass at each
head. A waiter at the head on both keys is charged once. Cancellation and
freshness continue to retire the original mechanical ticket.

The requested-execution scan advances its cursor when it selects a batch.
Read, readiness and acknowledgement checks may skip a candidate. Its place
in this scan still counts, so the next batch can reach later signed requests.
The scheduled-rule scan has a tighter preparation limit. Its cursor advances
only through rules actually visited before that limit, so a busy catalog
cannot repeatedly skip the same rules in the second part of a scan batch.

## Rule readiness before admission

A rule needing a readiness probe uses the same resource queue once the
occurrence allocation is signed. The mechanical wait is tied to the rule
decision and the exact probe scope. Its deadline is the earlier of the
original occurrence deadline and the rule's validity limit. Housekeeping
refreshes only the queue position. It cannot take a resource, start a probe
or change the bypass count.

A ready wait can use one preparation in the next rule scan before the normal
cursor. The scheduler rechecks the signed occurrence and the live policy.
Starting a probe transfers the hold out of the wait cache, so expiry or
revocation cannot free a slot still held by native IO. Rule revocation and
revision remove waits tied to the withdrawn decision. Expiry, clock rollback
and an unavailable runtime remove passive waits.

## Authority

Selection and resource order only govern the opportunity to run. The existing
signed admission, original deadline, ownership check and effect reservation
still govern execution. A successful scan, resource release or lost
acknowledgement never renews authority. Stop leaves an outstanding native
worker's slot held until the existing drain path releases it.

This decision extends the current coordinator and cursor. It needs no new
scheduler, persisted priority value, worker class or host service. The
[validation receipt](../evidence/m4-resource-fairness/receipt.json) covers the
new regressions and the native test scope.
