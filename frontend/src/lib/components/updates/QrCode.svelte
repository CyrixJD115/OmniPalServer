<script lang="ts">
  /**
   * Draws a QR module matrix (rows of '0'/'1', 1 = dark) as an SVG with its
   * own quiet zone, dark on white whatever the theme: phone cameras read
   * that reliably.
   */
  let { rows, size = 232, label = 'Steam sign-in QR code' }: { rows: string[]; size?: number; label?: string } = $props();

  const QUIET = 3;
  const n = $derived(Math.max(rows.length, ...rows.map((r) => r.length)));
  const dim = $derived(n + QUIET * 2);
  // One path of unit squares, merged per horizontal run.
  const path = $derived.by(() => {
    let d = '';
    rows.forEach((row, y) => {
      let x = 0;
      while (x < row.length) {
        if (row[x] !== '1') { x++; continue; }
        let end = x;
        while (end < row.length && row[end] === '1') end++;
        d += `M${x + QUIET} ${y + QUIET}h${end - x}v1h-${end - x}z`;
        x = end;
      }
    });
    return d;
  });
</script>

<svg viewBox="0 0 {dim} {dim}" width={size} height={size} role="img" aria-label={label}
     shape-rendering="crispEdges" class="rounded-md">
  <rect width={dim} height={dim} fill="#fff" />
  <path d={path} fill="#000" />
</svg>
