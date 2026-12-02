import { describe, expect, it } from "vitest";
import type { OrganisationRecord } from "./api/types";
import { canActAs, progress, serviceActions } from "./organisationState";

const record = (change: Partial<OrganisationRecord> = {}): OrganisationRecord => ({
  id: "0b6c3f5e-2a4d-4e0f-9a4b-1c2d3e4f5a6b",
  name: "Example Office",
  time_zone: "Europe/Amsterdam",
  hostnames: ["office.example.com"],
  sip_domain: null,
  ims_domain: null,
  ims_pcscf: null,
  conference_factory_uri: null,
  external_ref: null,
  teams_label: null,
  dialling_plan: null,
  has_administrator: true,
  open_invite: null,
  disabled_at: null,
  ...change,
});

describe("an organisation's state in the console", () => {
  it("says disabled before anything else, and what it waits for otherwise", () => {
    expect(progress(record())).toEqual({ className: "pill ok", label: "Has administrator" });
    expect(progress(record({ disabled_at: "2026-10-20T09:00:00Z" }))).toEqual({ className: "pill crit", label: "Disabled" });
    // Disabled wins even over a missing hostname, which would otherwise be the warning shown.
    expect(progress(record({ hostnames: [], disabled_at: "2026-10-20T09:00:00Z" })).label).toBe("Disabled");
    expect(progress(record({ hostnames: [] })).label).toBe("No hostname");
  });

  it("says no administrator yet, not a failure, for an organisation nobody has been invited to run", () => {
    expect(progress(record({ has_administrator: false }))).toEqual({ className: "pill idle", label: "No administrator yet" });
    expect(progress(record({ has_administrator: false, open_invite: { id: "6a1f0e2d-3c4b-4a59-8e7f-0a1b2c3d4e5f", email: "admin@example.com", role: "admin", invited_by: null, expires_at: "2026-12-09T09:00:00Z" } })).label).toBe("Invited");
  });

  it("offers acting as any organisation with a hostname, administrator or not", () => {
    expect(canActAs(record({ has_administrator: false }))).toBe(true);
    expect(canActAs(record())).toBe(true);
    expect(canActAs(record({ has_administrator: false, hostnames: [] }))).toBe(false);
  });

  it("offers deleting only once it is disabled, and disabling only while it is enabled", () => {
    expect(serviceActions(record())).toEqual({ disable: true, enable: false, delete: false });
    expect(serviceActions(record({ disabled_at: "2026-10-20T09:00:00Z" }))).toEqual({
      disable: false,
      enable: true,
      delete: true,
    });
  });
});
