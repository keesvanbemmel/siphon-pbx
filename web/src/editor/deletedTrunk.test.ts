// A Divert or Dial out block that still names a trunk the organisation deleted.
//
// The validator refuses such a flow, so the form has to show the trunk and let it be switched off.

import { Children, createElement, isValidElement, type ReactElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Trunk } from "../api/types";
import { SwitchRow } from "../components/Fields";
import { type Directory, emptyDirectory } from "../directory";
import type { Block, FlowNode } from "../flow/model";
import { BlockForm, TrunkSwitches } from "./BlockForm";
import { blockParams, blockTitle } from "./summary";

const CARRIER = "11111111-1111-4111-8111-111111111111";
const BACKUP = "22222222-2222-4222-8222-222222222222";
const GONE = "00000000-0000-4000-8000-000000000000";
const GONE_LABEL = "a trunk this organisation no longer has";

const directory: Directory = {
  ...emptyDirectory(),
  loaded: true,
  trunks: [
    { id: CARRIER, name: "carrier" },
    { id: BACKUP, name: "backup" },
  ] as unknown as Trunk[],
};

const divert = (trunks: string[]): Block => ({
  type: "divert",
  target: { to: "number", number: "+15550188", trunks, send_as: { form: "e164" }, caller_id: { from: "caller" } },
  reason: "no_answer",
  ring_secs: 20,
});

const dialOut = (trunks: string[]): Block => ({
  type: "dial_out",
  trunks,
  number: { form: "e164" },
  caller_id: { from: "trunk" },
  ring_secs: 30,
});

function inspector(block: Block, seen: Directory = directory): string {
  const node: FlowNode = { id: "out", position: { x: 0, y: 0 }, block };
  return renderToStaticMarkup(
    createElement(BlockForm, {
      node,
      flow: { name: "Main line", nodes: [node], edges: [] },
      directory: seen,
      onChange: () => {},
      onPick: () => {},
    }),
  );
}

type Row = Parameters<typeof SwitchRow>[0];

/** The switches the trunk list draws, with their handlers, and what the last change left in the block. */
function switches(value: string[]): { rows: Row[]; changed: () => string[] | undefined } {
  let last: string[] | undefined;
  const list = TrunkSwitches({ directory, value, onChange: (trunks) => (last = trunks) }) as ReactElement<{ children: ReactNode }>;
  const rows = Children.toArray(list.props.children)
    .filter((child): child is ReactElement<Row> => isValidElement(child) && child.type === SwitchRow)
    .map((child) => child.props);
  return { rows, changed: () => last };
}

describe.each([
  ["Divert", divert],
  ["Dial out", dialOut],
])("the %s form", (_name, block) => {
  it("shows a deleted trunk with the id the validator names, and none when every trunk is there", () => {
    const form = inspector(block([GONE]));
    expect(form).toContain(GONE_LABEL);
    expect(form).toContain(GONE);
    expect(form).toContain("carrier");
    expect(inspector(block([CARRIER]))).not.toContain(GONE_LABEL);
  });

  it("shows it when the organisation has no trunk left", () => {
    expect(inspector(block([GONE]), { ...directory, trunks: [] })).toContain(GONE_LABEL);
  });

  it("calls no trunk deleted before the directory has loaded", () => {
    expect(inspector(block([CARRIER]), emptyDirectory())).not.toContain(GONE_LABEL);
  });
});

describe("the trunk switches", () => {
  it("switch a deleted trunk off and leave the others in their order", () => {
    const { rows, changed } = switches([BACKUP, GONE, CARRIER]);
    const gone = rows.find((row) => row.label === GONE_LABEL);
    expect(gone?.on).toBe(true);
    gone?.onChange(false);
    expect(changed()).toEqual([BACKUP, CARRIER]);
  });

  it("switch a trunk the organisation has on, last, and off", () => {
    const on = switches([BACKUP]);
    on.rows.find((row) => row.label === "carrier")?.onChange(true);
    expect(on.changed()).toEqual([BACKUP, CARRIER]);
    const off = switches([BACKUP, CARRIER]);
    off.rows.find((row) => row.label === "backup")?.onChange(false);
    expect(off.changed()).toEqual([CARRIER]);
  });
});

describe("the card", () => {
  it("tells a trunk that is gone from no trunk", () => {
    expect(blockTitle(dialOut([GONE]), directory)).toBe("a trunk that is gone");
    expect(blockTitle(dialOut([]), directory)).toBe("no trunk");
    expect(blockParams(divert([GONE]), directory)).toContain("a trunk that is gone");
    expect(blockParams(divert([]), directory)).toContain("no trunk");
    expect(blockParams(divert([CARRIER]), directory)).toContain("carrier");
  });
});
