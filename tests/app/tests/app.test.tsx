import { expect, open, test } from "nsh/test";

test("every recognition check passes with the platform engine", async () => {
  const app = await open("../App.tsx", { width: 480, height: 800 });
  let report: string[] = [];
  for (let tries = 0; tries < 900 && !report.includes("done"); tries++) {
    await new Promise((done) => setTimeout(done, 200));
    report = app.texts().flatMap((text) => text.split("\n"));
  }
  expect(report.filter((line) => line.startsWith("FAIL"))).toEqual([]);
  expect(report).toContain("done");
}, 300000);
