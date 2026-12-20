/** What to call a world: its panel name, the name in the save, or its id. */
export function worldName(w: { id: string; label: string | null; name: string | null }): string {
  return w.label ?? w.name ?? w.id;
}
