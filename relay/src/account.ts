import { DurableObject } from "cloudflare:workers";

import { MAX_CONNECTIONS, MAX_ROOMS } from "./limits.ts";

type Lease = { connections: number; until: number };

const LEASES = "leases";

// Counts the connections of one user over all rooms. A room that is gone without a word loses its lease.
export class Account extends DurableObject {
  // `connections` is all that the room has, so a repeated call changes nothing.
  hold(room: string, connections: number, durationMs: number) {
    const now = Date.now();
    const saved = this.ctx.storage.kv.get<Record<string, Lease>>(LEASES) ?? {};
    const leases = new Map(Object.entries(saved).filter(([, { until }]) => until > now));
    const held = leases.get(room)?.connections ?? 0;
    leases.delete(room);
    const others = [...leases.values()].reduce((sum, lease) => sum + lease.connections, 0);
    const isAllowed =
      connections <= held || (leases.size < MAX_ROOMS && others + connections <= MAX_CONNECTIONS);
    const granted = isAllowed ? connections : held;
    if (granted > 0) leases.set(room, { connections: granted, until: now + durationMs });
    if (leases.size > 0) this.ctx.storage.kv.put(LEASES, Object.fromEntries(leases));
    else this.ctx.storage.kv.delete(LEASES);
    return isAllowed;
  }
}
