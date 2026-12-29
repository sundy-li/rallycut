import { describe, expect, it } from "vitest";
import { previewSrc, projectFromApi } from "./preview";

describe("previewSrc", () => {
  it("keeps the desktop media route", () => {
    expect(previewSrc("p1", "s1", 2, "/data/clip.mp4", false)).toBe(
      "/media/source?project=p1&v=s1&preview=2",
    );
  });
  it("plays the Android private copy as a local file", () => {
    expect(
      previewSrc("p1", "s1", 0, "/data/user/0/org.rallycut.trial/files/media/a.mp4", true),
    ).toBe("file:///data/user/0/org.rallycut.trial/files/media/a.mp4");
  });
});

describe("projectFromApi", () => {
  it("unwraps a State payload that was returned instead of a Project", () => {
    const project = { id: "p1", video: { path: "/tmp/a.mp4" } };
    expect(projectFromApi({ project, project_path: "/tmp/p.json" })).toEqual(
      project,
    );
    expect(projectFromApi(project)).toEqual(project);
  });
});
