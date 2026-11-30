// A PERSON — one header (face, name, Edit) over three tabs: Today
// (/child/:key), Activity (/child/:key/activity) and Rules (/child/:key/rules). The person comes from the family store.
// Calls: GET /api/family (via lib/family), PATCH /api/members/{id}.
import { useMemo, useState } from "react";
import { NavLink, useParams } from "react-router-dom";
import * as api from "../api";
import type { FamilyChild } from "../types";
import { useToast, errMsg } from "../lib/toast";
import { useFamily, familyChanged } from "../lib/family";
import { sentence } from "../lib/format";
import { Avatar } from "../components/AvatarRing";
import { Button } from "../components/Button";
import { Modal } from "../components/Modal";
import { TextInput } from "../components/TextInput";
import { PageHead } from "../layout/PageHead";
import { FacePicker } from "./Family";
import { PersonToday } from "./PersonToday";
import { PersonRules } from "./PersonRules";
import { PersonActivity } from "./PersonActivity";

/** What both tabs need, and the one way to change anything. */
export interface PersonCtx {
  child: FamilyChild;
  busy: boolean;
  /** Do it, say so, refresh the family. */
  change: (done: string, fn: () => Promise<unknown>) => Promise<boolean>;
}

function IdentitySheet({ child, onClose, change }: { child: FamilyChild; onClose: () => void; change: PersonCtx["change"] }) {
  const [name, setName] = useState(child.name);
  const [face, setFace] = useState(child.avatar ?? "");
  const patch = {
    ...(name.trim() && name.trim() !== child.name ? { display_name: name.trim() } : {}),
    ...(face !== (child.avatar ?? "") ? { avatar: face } : {}),
  };
  return (
    <Modal
      open
      onClose={onClose}
      title={`Edit ${child.name}`}
      footer={
        <>
          <Button variant="quiet" onClick={onClose}>
            Cancel
          </Button>
          <Button
            disabled={Object.keys(patch).length === 0}
            onClick={() => {
              onClose();
              void change(`Saved ${patch.display_name ?? child.name}.`, () => api.updateMember(child.id, patch));
            }}
          >
            Save
          </Button>
        </>
      }
    >
      <div className="stack">
        <TextInput label="Name" value={name} onChange={(e) => setName(e.target.value)} maxLength={64} autoComplete="off" />
        <FacePicker name={name} face={face} onPick={setFace} />
      </div>
    </Modal>
  );
}

export function Person({ tab }: { tab: "today" | "activity" | "rules" }) {
  const { key = "" } = useParams();
  const { toast } = useToast();
  const fam = useFamily();
  const [busy, setBusy] = useState(false);
  const [editing, setEditing] = useState(false);
  const child = useMemo(() => fam.children.find((c) => c.key === key) ?? null, [fam.children, key]);

  if (!child) {
    return (
      <div className="page pp">
        <PageHead back={{ to: "/", label: "Family" }} title={fam.loading ? " " : "Nobody here"} />
        {!fam.loading && (
          <div className="banner" role="status">
            <p className="banner-main">{fam.error ?? "There's no one like that in your family."}</p>
          </div>
        )}
      </div>
    );
  }

  async function change(done: string, fn: () => Promise<unknown>): Promise<boolean> {
    setBusy(true);
    try {
      await fn();
      toast(done);
      return true;
    } catch (e) {
      toast(sentence(errMsg(e, "That didn't go through. Try again.")), "crit");
      return false;
    } finally {
      setBusy(false);
      familyChanged();
    }
  }

  const ctx: PersonCtx = { child, busy, change };
  const base = `/child/${encodeURIComponent(child.key)}`;
  const where = child.devices.length === 0 ? "No computer yet" : child.devices.map((d) => d.name).join(" · ");
  const tabClass = ({ isActive }: { isActive: boolean }) => `pp-tab${isActive ? " active" : ""}`;

  return (
    <div className="page pp">
      <PageHead
        back={{ to: "/", label: "Family" }}
        lead={<Avatar name={child.name} seed={child.key} avatar={child.avatar} size={56} />}
        title={child.name}
        sub={where}
        actions={
          <Button variant="secondary" size="sm" icon="edit" onClick={() => setEditing(true)}>
            Edit
          </Button>
        }
      />
      <nav className="pp-tabs" aria-label={`${child.name}'s page`}>
        <NavLink end to={base} className={tabClass}>
          Today
        </NavLink>
        <NavLink to={`${base}/activity`} className={tabClass}>
          Activity
        </NavLink>
        <NavLink to={`${base}/rules`} className={tabClass}>
          Rules
        </NavLink>
      </nav>
      {tab === "today" ? <PersonToday ctx={ctx} /> : tab === "activity" ? <PersonActivity ctx={ctx} /> : <PersonRules ctx={ctx} />}
      {editing && <IdentitySheet child={child} onClose={() => setEditing(false)} change={change} />}
    </div>
  );
}
