export interface ProgressionResponse {
  Meta?: { Player?: string };
  Progression?: { Player?: { level?: number; exp?: number } };
}

/** Some builds and modded servers may use different thresholds or XP within
 * a level. Never silently turn an inconsistent reading into an XP grant. */
export function totalXp(response: ProgressionResponse, player: string, thresholds: number[]) {
  const { level, exp } = response.Progression?.Player ?? {};
  if (response.Meta?.Player !== player || typeof level !== 'number' || typeof exp !== 'number'
      || !Number.isSafeInteger(level) || !Number.isSafeInteger(exp) || level < 1 || level > thresholds.length) {
    throw new Error('Could not verify the player and XP reading. Enter the current total manually.');
  }
  if (exp < thresholds[level - 1] || (level < thresholds.length && exp >= thresholds[level])) {
    throw new Error('XP and level disagree with the built-in table. Check the server’s XP settings.');
  }
  return { level, exp };
}
