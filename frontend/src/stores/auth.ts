import { writable, derived } from 'svelte/store';

export interface UserInfo {
  username: string;
  role: string;
  /** Every role held (the `role` field is only the first, for display). */
  roles?: string[];
  display_name: string;
  created_at: string;
  last_login: string;
  permissions: string[];
  /** Holds the owner sentinel (server-computed; the role can be renamed). */
  is_owner?: boolean;
  /** True while the seeded default password is still active (first run). */
  default_credentials?: boolean;
}

export const currentUser = writable<UserInfo | null>(null);
export const authToken = writable<string>('');

export const userPermissions = derived(currentUser, ($u) => $u?.permissions ?? []);
export const isPanelOwner = derived(currentUser, ($u) => $u?.is_owner === true);
/** May set CPU/memory/Docker options: the panel owner or a global INSTANCES_LIMITS grant. */
export const canManageInfrastructure = derived(
  currentUser,
  ($u) => $u?.is_owner === true || ($u?.permissions ?? []).includes('INSTANCES_LIMITS')
);
