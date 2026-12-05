/**
 * Instance create/edit form models shared by the instances page and its
 * modals, plus the bind-mount textarea parser.
 */
import type { AccessEntry } from '$types/index';

export interface CreateInstanceForm {
  name: string;
  gamePort: string | number;
  queryPort: string | number;
  bindIp: string;
  memory: string | number;
  cpus: string | number;
  image: string;
  mounts: string;
  autostart: boolean;
  multithreading: boolean;
  community: boolean;
  enableUe4ss: boolean;
}

export interface EditInstanceForm {
  name: string;
  port: string | number;
  queryPort: string | number;
  bindIp: string;
  memory: string | number;
  cpus: string | number;
  image: string;
  mounts: string;
  autostart: boolean;
  multithreading: boolean;
  community: boolean;
  enableUe4ss: boolean;
  ue4ssVersion: string;
  ue4ssForceUpdate: boolean;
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
  if (form.image.trim() || mounts.length || form.bindIp.trim()) {
    payload.docker = {
      image: form.image.trim() || null,
      bind_ip: form.bindIp.trim() || null,
      extra_mounts: mounts,
    };
  }
  return payload;
}

/** Parse the one-per-line "host:container[:opts]" textarea into a mount list. */
export function parseMounts(raw: string): string[] {
  return raw
    .split('\n')
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
}
