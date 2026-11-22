// A QR code as one SVG path (qrcode-generator does the encoding). Always dark
// modules on a white plate with a quiet zone — in dark mode too: an inverted
// code is one that some phone cameras won't read.
import { useMemo } from "react";
import qrcode from "qrcode-generator";

export function QrCode({ value, size = 200, label }: { value: string; size?: number; label: string }) {
  const { n, d } = useMemo(() => {
    const qr = qrcode(0, "M");
    qr.addData(value);
    qr.make();
    const n = qr.getModuleCount();
    let d = "";
    for (let r = 0; r < n; r++) for (let c = 0; c < n; c++) if (qr.isDark(r, c)) d += `M${c + 4} ${r + 4}h1v1h-1z`;
    return { n: n + 8, d };
  }, [value]);
  return (
    <svg className="qr" width={size} height={size} viewBox={`0 0 ${n} ${n}`} role="img" aria-label={label} shapeRendering="crispEdges">
      <rect width={n} height={n} fill="#fff" rx={2} />
      <path d={d} fill="#1e1c19" />
    </svg>
  );
}
