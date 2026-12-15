/**
 * Instance create/edit form models shared by the instances page and its
 * modals, plus the bind-mount textarea parser.
 */
import type { AccessEntry, Exposure, PortPublish } from '$types/index';
import { hostPortOf } from './exposure.ts';

/** Per-port exposure fields shared by the create and edit forms. */
export interface ExposureFields {
  gameExpose: Exposure;
  queryExpose: Exposure;
  restExpose: Exposure;
  /** Blank = the container's own port. */
  restHostPort: string | number;
  rconExpose: Exposure;
  rconHostPort: string | number;
  /** The security-warning checkbox for exposing REST/RCON. */
  acknowledgeRisk: boolean;
}

/** New instances: game ports public, REST and RCON inside Docker only. */
export function defaultExposure(): ExposureFields {
  return {
    gameExpose: 'public',
    queryExpose: 'public',
    restExpose: 'internal',
    restHostPort: '',
    rconExpose: 'internal',
    rconHostPort: '',
    acknowledgeRisk: false,
  };
}

/** The exposure keys of a `docker` request body. */
export function exposureBody(f: ExposureFields): Record<string, unknown> {
  const service = (expose: Exposure, port: string | number) => ({
    expose,
    host_port: expose === 'internal' ? null : hostPortOf(port) || null,
  });
  return {
    game_expose: f.gameExpose,
    query_expose: f.queryExpose,
    rest: service(f.restExpose, f.restHostPort),
    rcon: service(f.rconExpose, f.rconHostPort),
  };
}

/** Whether the form differs from the API defaults (anything to send). */
export function exposureIsDefault(f: ExposureFields): boolean {
  return f.gameExpose === 'public' && f.queryExpose === 'public' && f.restExpose === 'internal' && f.rconExpose === 'internal';
}

export interface CreateInstanceForm extends ExposureFields {
  name: string;
  gamePort: string | number;
  queryPort: string | number;
  bindIp: string;
  memory: string | number;
  cpus: string | number;
  image: string;
  mounts: string;
  /** One `host[:container][/tcp|udp]` per line. */
  ports: string;
  autostart: boolean;
  multithreading: boolean;
  community: boolean;
  enableUe4ss: boolean;
}

export interface EditInstanceForm extends ExposureFields {
  name: string;
  port: string | number;
  queryPort: string | number;
  bindIp: string;
  memory: string | number;
  cpus: string | number;
  image: string;
  mounts: string;
  ports: string;
  autostart: boolean;
  multithreading: boolean;
  community: boolean;
  enableUe4ss: boolean;
  ue4ssVersion: string;
  ue4ssForceUpdate: boolean;
  /** Steam login for game updates: blank keeps what is saved. */
  steamUsername: string;
  steamPassword: string;
  /** Remove the saved Steam login. */
  steamClear: boolean;
  access: AccessEntry[];
}

/**
 * Build the create request. CPU/memory limits and Docker options are only
 * sent when the account may set them (`canSetResources`); otherwise the
 * server assigns them (the creator's quota share, or none).
 */
export function toPayload(form: CreateInstanceForm, canSetResources = true): Record<string, unknown> {
  const payload: Record<string, unknown> = {
    name: form.name,
    port: Number(form.gamePort) || 0,
    palworld: {
      query_port: Number(form.queryPort) || 0,
      flags: {
        multithreading: form.multithreading,
        community: form.community,
      },
      enable_ue4ss: form.enableUe4ss,
    },
    autostart: form.autostart,
  };
  if (!canSetResources) return payload;
  if (Number(form.memory) > 0) payload.memory_mb = Number(form.memory);
  if (Number(form.cpus) > 0) payload.cpus = Number(form.cpus);
  const mounts = parseMounts(form.mounts);
  const ports = parseMounts(form.ports);
  if (form.image.trim() || mounts.length || form.bindIp.trim() || ports.length || !exposureIsDefault(form)) {
    payload.docker = {
      image: form.image.trim() || null,
      bind_ip: form.bindIp.trim() || null,
      extra_mounts: mounts,
      extra_ports: ports,
      ...exposureBody(form),
    };
    if (form.acknowledgeRisk) payload.acknowledge_exposure_risk = true;
  }
  return payload;
}

/** A published port as the `host:container/proto` line the editor shows. */
export function portSpec(p: PortPublish): string {
  return `${p.host}:${p.container || p.host}/${p.proto ?? 'tcp'}`;
}

/**
 * Normalize one editor line (`17993`, `17994:17993`, `25575/UDP`) to
 * `host:container/proto`, so an unchanged list compares equal to the
 * server's. Lines that do not parse pass through for the server to refuse.
 */
export function normalizePort(line: string): string {
  const m = /^\s*(\d+)\s*(?::\s*(\d+)\s*)?(?:\/\s*(tcp|udp)\s*)?$/i.exec(line);
  if (!m) return line.trim();
  return `${m[1]}:${m[2] ?? m[1]}/${(m[3] ?? 'tcp').toLowerCase()}`;
}

/** Parse the one-per-line "host:container[:opts]" textarea into a mount list. */
export function parseMounts(raw: string): string[] {
  return raw
    .split('\n')
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
}
