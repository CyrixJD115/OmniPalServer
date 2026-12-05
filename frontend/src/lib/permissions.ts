/**
 * The permission catalog: display labels and editor grouping. Mirrors
 * auth::PERMISSIONS on the backend — the backend list remains the authority.
 */
import { ALL_PERMISSIONS, INSTANCE_PERMISSIONS } from '$types/index';

export interface PermMeta {
  perm: string;
  label: string;
  hint: string;
}

export const PERM_GROUPS: { label: string; hint: string; perms: PermMeta[] }[] = [
  {
    label: 'Console & runtime',
    hint: 'Live console and server lifecycle on instances this role can reach',
    perms: [
      { perm: 'CONSOLE_VIEW', label: 'View console', hint: 'Read the live server console' },
      { perm: 'CONSOLE_SEND', label: 'Announce in-game', hint: 'Broadcast messages through the game REST API' },
      { perm: 'SERVER_VIEW', label: 'View status', hint: 'See status, metrics, build versions and the game REST API' },
      { perm: 'SERVER_MANAGE', label: 'Start / stop / configure', hint: 'Start, stop, restart, update, and edit supervisor settings' },
    ],
  },
  {
    label: 'World & mods',
    hint: 'World settings, mods and the file explorer',
    perms: [
      { perm: 'PROPERTIES_VIEW', label: 'View world settings', hint: 'Read PalWorldSettings.ini and Engine.ini' },
      { perm: 'PROPERTIES_EDIT', label: 'Edit world settings', hint: 'Change PalWorldSettings.ini and Engine.ini values' },
      { perm: 'MODS_VIEW', label: 'View mods', hint: 'List UE4SS, logic (.pak) and native mods' },
      { perm: 'MODS_MANAGE', label: 'Manage mods', hint: 'Upload, enable/disable and delete mods' },
      { perm: 'FILES_VIEW', label: 'View files', hint: 'Browse the instance file tree and download files' },
      { perm: 'FILES_WRITE', label: 'Write instance files', hint: 'Upload, edit, rename, create and delete files in the explorer' },
    ],
  },
  {
    label: 'Players & backups',
    hint: 'Player moderation, whitelisting and save protection',
    perms: [
      { perm: 'PLAYERS_VIEW', label: 'View players', hint: 'See the online list and join history' },
      { perm: 'PLAYERS_KICK', label: 'Kick players', hint: 'Kick players from the server' },
      { perm: 'PLAYERS_BAN', label: 'Ban & whitelist', hint: 'Ban/unban players and manage the whitelist' },
      { perm: 'BACKUPS_VIEW', label: 'View backups', hint: 'List backups and history' },
      { perm: 'BACKUPS_CREATE', label: 'Create backups', hint: 'Run backups on demand' },
      { perm: 'BACKUPS_RESTORE', label: 'Restore backups', hint: 'Restore the save tree from backups' },
      { perm: 'BACKUPS_DELETE', label: 'Delete backups', hint: 'Delete backup archives' },
    ],
  },
  {
    label: 'Instances',
    hint: 'Multi-instance management. Sharing and deletion also work per-instance',
    perms: [
      { perm: 'INSTANCES_CREATE', label: 'Create instances', hint: 'Create new servers (global only; quotas still apply)' },
      { perm: 'INSTANCES_VIEW_ALL', label: 'See all instances', hint: 'Discover and reach every instance (admin-level)' },
      { perm: 'INSTANCES_SHARE', label: 'Manage shares', hint: 'Grant and revoke instance access (also grantable per-instance)' },
      { perm: 'INSTANCES_DELETE', label: 'Delete instances', hint: 'Delete any instance they can reach (global only; owners can always delete their own)' },
      { perm: 'INSTANCES_CONFIGURE', label: 'Configure instances', hint: 'Rename, change ports, launch options and the backup schedule (also grantable per-instance)' },
      { perm: 'INSTANCES_LIMITS', label: 'Change CPU, memory & Docker', hint: 'Set CPU/memory limits and Docker options on any instance. Panel-wide only: sharing an instance never grants it' },
    ],
  },
  {
    label: 'Users & roles',
    hint: 'Account management. Delegation is bounded: you cannot grant what you do not hold',
    perms: [
      { perm: 'USERS_VIEW', label: 'View users', hint: 'See the user list' },
      { perm: 'USERS_CREATE', label: 'Create users', hint: 'Add accounts' },
      { perm: 'USERS_EDIT', label: 'Edit users', hint: 'Change names, passwords, roles and quotas*' },
      { perm: 'USERS_DELETE', label: 'Delete users', hint: 'Remove accounts' },
      { perm: 'ROLES_MANAGE', label: 'Manage roles', hint: 'Create, edit and delete roles' },
    ],
  },
  {
    label: 'Panel',
    hint: 'Panel-level views and settings',
    perms: [
      { perm: 'AUDIT_VIEW', label: 'View audit log', hint: 'Read the audit trail' },
      { perm: 'SETTINGS_VIEW', label: 'View settings', hint: 'See panel settings' },
      { perm: 'SETTINGS_EDIT', label: 'Edit settings', hint: 'Change panel settings' },
    ],
  },
];

export const PERM_LABEL: Record<string, string> = Object.fromEntries(
  PERM_GROUPS.flatMap((g) => g.perms.map((p) => [p.perm, p.label]))
);

export function isInstancePermission(perm: string): boolean {
  return (INSTANCE_PERMISSIONS as readonly string[]).includes(perm);
}

export function allKnownPermissions(): string[] {
  return [...ALL_PERMISSIONS];
}

export function hexColor(color: string): string {
  const hex = (color || '').replace('#', '');
  return /^[0-9a-fA-F]{6}$/.test(hex) ? `#${hex}` : '#99AAB5';
}

/** A Discord-flavored preset palette for role colors. */
export const COLOR_PRESETS = [
  '5865F2', '57F287', 'FEE75C', 'EB459E', 'ED4245',
  'F0B232', '3498DB', '2ECC71', '9B59B6', '99AAB5',
];
