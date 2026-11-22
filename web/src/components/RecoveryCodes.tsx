// A parent's recovery codes, shown the one time they exist in plain text:
// eight one-use codes for "Lost your passkey?". Copy, print, then "I saved them".
import { Button } from "./Button";

export function RecoveryCodes({ codes, onDone }: { codes: string[]; onDone: () => void }) {
  return (
    <div className="rc-sheet">
      <p className="dialog-lede">
        If you ever lose your passkey, one of these signs you in. Each works once. Keep them somewhere safe — you'll
        only see them now.
      </p>
      <ol className="rc-grid">
        {codes.map((c) => (
          <li key={c} className="rc-code">
            {c}
          </li>
        ))}
      </ol>
      <p className="rc-foot">OpenScreenTime · recovery codes · {window.location.host}</p>
      <div className="rc-actions">
        <Button variant="quiet" onClick={() => window.print()}>
          Print
        </Button>
        <Button variant="secondary" icon="copy" onClick={() => void navigator.clipboard?.writeText(codes.join("\n"))}>
          Copy all
        </Button>
        <Button onClick={onDone}>I saved them</Button>
      </div>
    </div>
  );
}
