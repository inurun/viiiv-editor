import { expect, test } from "vitest";

import { describe } from "../src/describe";
import type { Capability } from "../src/ipc";

test("a command is shown with every argument and its folder", () => {
  const command: Capability = {
    "run-command": {
      name: "encode",
      program: "ffmpeg",
      args: [{ literal: "-i x" }, "path", { choice: ["wav", "mp3"] }],
      folder: "artifacts",
    },
  };
  expect(describe(command, [])).toBe(
    'Project 内の Plugin 専用フォルダで実行する：ffmpeg "-i x" <フォルダ内のファイル> <"wav" か "mp3">',
  );
});

test("a server that a person changed is shown with the declared one", () => {
  const declared = "http://127.0.0.1:50021";
  const http: Capability = {
    "connect-http": { name: "engine", origin: declared, routes: [{ method: "GET", path: "/a" }] },
  };
  const endpoint = { name: "engine", declared, origin: declared };
  expect(describe(http, [endpoint])).toBe(`${declared} と通信する（GET /a）`);
  const origin = "http://192.0.2.1:50021";
  expect(describe(http, [{ ...endpoint, origin }])).toBe(
    `${origin}（変更前は ${declared}） と通信する（GET /a）`,
  );
});
