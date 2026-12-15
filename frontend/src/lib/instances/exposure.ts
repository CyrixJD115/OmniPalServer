/**
 * Per-port network exposure for an instance's container: the choices, the
 * security warning the REST API and RCON need before they leave the
 * container, and the port-forward note for Public ports. The API enforces
 * the same rules (`acknowledge_exposure_risk`); this mirrors them so the
 * form can warn before the request is sent.
 */
import type { Exposure } from '$types/index';

export const EXPOSURE_CHOICES: Array<{ value: Exposure; label: string; hint: string }> = [
  { value: 'internal', label: 'Inside Docker only', hint: 'Not published. Only the container (and the panel, through docker exec) can reach it.' },
  { value: 'local', label: 'This machine only', hint: 'Published on 127.0.0.1: programs on this host only.' },
  { value: 'public', label: 'Public', hint: 'Published on the bind IP, or every interface when none is set.' },
];

/** Exposure values in the order of how far they reach. */
const RANK: Record<Exposure, number> = { internal: 0, local: 1, public: 2 };

/** One REST/RCON exposure as the form holds it. */
export interface ServiceChoice {
  expose: Exposure;
  /** Host port; blank = the container port. */
  hostPort: string | number;
}

/**
 * The services that become more reachable than they were (or Public on a
 * different bind IP): exactly the cases the API refuses without an
 * acknowledgement.
 */
export function widenedServices(
  before: { rest: Exposure; rcon: Exposure; bindIp: string },
  after: { rest: Exposure; rcon: Exposure; bindIp: string },
): string[] {
  const out: string[] = [];
  const pairs: Array<[string, Exposure, Exposure]> = [
    ['REST API', before.rest, after.rest],
    ['RCON', before.rcon, after.rcon],
  ];
  for (const [name, was, now] of pairs) {
    const moved = now === 'public' && before.bindIp.trim() !== after.bindIp.trim();
    if (RANK[now] > RANK[was] || moved) out.push(name);
  }
  return out;
}

/** The warning shown (and acknowledged) before exposing REST/RCON. */
export function securityWarning(services: string[]): string {
  const what = services.join(' and ');
  const rcon = services.includes('RCON') ? ', and run any admin command' : '';
  return `The ${what} gives full admin control of this server (kick, ban, broadcast, save, shut it down${rcon}), and it is not encrypted: the admin password crosses the network in the clear. Anyone who can reach the port can try to guess that password. The panel never needs it exposed — it talks to the server through Docker. If you go ahead, keep AdminPassword long and random, prefer "This machine only" or a VPN/Tailscale bind IP over Public, and switch back to "Inside Docker only" when you are done.`;
}

/** The note every Public port gets. */
export function portForwardNote(ports: string): string {
  return `Public only opens ${ports} on this host. For players or tools on the internet to reach it, the router or firewall in front of this host must forward it here. If you do not own or run this network (a hosting provider, school, workplace or shared network), ask its system administrator to set up the port forward; if you do, add it in your router yourself.`;
}

/** A form's host port as a number; 0 when blank or invalid. */
export function hostPortOf(value: string | number): number {
  const n = Number(value);
  return Number.isInteger(n) && n > 0 && n <= 65535 ? n : 0;
}

/**
 * Ports this one form publishes twice on the same protocol (the API refuses
 * them too). Returns a readable problem or null.
 */
export function duplicatePorts(entries: Array<{ label: string; port: number; proto: 'tcp' | 'udp'; published: boolean }>): string | null {
  const seen = new Map<string, string>();
  for (const e of entries) {
    if (!e.published || e.port === 0) continue;
    const key = `${e.port}/${e.proto}`;
    const first = seen.get(key);
    if (first) return `The ${first} and ${e.label} ports both use ${key} on the host.`;
    seen.set(key, e.label);
  }
  return null;
}
