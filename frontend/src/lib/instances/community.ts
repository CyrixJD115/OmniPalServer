/**
 * Community-listing helpers for the instances page.
 *
 * Palworld's in-game community browser is fed by the `-publiclobby` launch
 * argument (official docs, "Configure the server"); the game then advertises
 * the public IP and port from PalWorldSettings.ini. There is no ini switch
 * for the listing itself.
 *
 * Pure on purpose — no stores or API client — so `community.test.ts` runs
 * without any app bootstrap.
 */

/**
 * Addresses the internet cannot reach: RFC1918, loopback, link-local, the
 * carrier-grade NAT block Tailscale addresses live in (100.64.0.0/10), and
 * IPv6 unique-local / link-local. Anything unparseable counts as public, so
 * a half-typed form field never nags.
 */
export function isPrivateBindIp(raw: string): boolean {
  const ip = raw.trim().toLowerCase();
  if (!ip) return false;
  if (ip.includes(':')) {
    if (ip === '::1') return true;
    const first = Number.parseInt(ip.slice(0, ip.indexOf(':')) || '0', 16);
    if (Number.isNaN(first)) return false;
    return (first & 0xfe00) === 0xfc00 || (first & 0xffc0) === 0xfe80;
  }
  const parts = ip.split('.').map(Number);
  if (parts.length !== 4 || parts.some((n) => !Number.isInteger(n) || n < 0 || n > 255)) {
    return false;
  }
  const [a, b] = parts;
  return (
    a === 10 ||
    a === 127 ||
    (a === 169 && b === 254) ||
    (a === 172 && b >= 16 && b <= 31) ||
    (a === 192 && b === 168) ||
    (a === 100 && b >= 64 && b <= 127)
  );
}

/** Why a listed server bound to a private address cannot be joined. */
export function communityExposureWarning(community: boolean, bindIp: string): string | null {
  if (!community || !isPrivateBindIp(bindIp)) return null;
  return `Ports are bound to ${bindIp.trim()}, which the internet cannot reach. The server will be listed, but joins will time out.`;
}
