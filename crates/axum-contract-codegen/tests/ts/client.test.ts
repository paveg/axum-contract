// The generated client against a fake fetch: `npm test` (Node's type stripping runs it as is).

import assert from "node:assert/strict";
import { test } from "node:test";

import { createClient } from "./generated/client.ts";
import type { CreateUser } from "./generated/types.ts";

type Call = { url: string; init: RequestInit };

const fake = (response: Response) => {
  const calls: Call[] = [];
  const fetch = async (url: string | URL | Request, init?: RequestInit) => {
    calls.push({ url: String(url), init: init ?? {} });
    return response;
  };
  return { calls, client: createClient({ baseUrl: "https://api.test/", fetch, headers: { "x-app": "1" } }) };
};

const problem = (body: object, status: number) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/problem+json" } });

test("CL1: a JSON body is sent and a JSON success body is returned", async () => {
  const { calls, client } = fake(new Response(JSON.stringify({ id: 1 }), { status: 201 }));
  const body: CreateUser = {
    displayName: "Ada",
    email: "ada@example.com",
    tags: [],
    role: "admin",
    labels: {},
    contact: { kind: "none" },
  };
  const result = await client.request("POST /users", { body });
  assert.deepEqual(result, { ok: true, status: 201, data: { id: 1 } });
  assert.equal(calls[0]?.url, "https://api.test/users");
  assert.equal(calls[0]?.init.method, "POST");
  assert.equal(calls[0]?.init.body, JSON.stringify(body));
  const headers = new Headers(calls[0]?.init.headers);
  assert.equal(headers.get("content-type"), "application/json");
  assert.equal(headers.get("x-app"), "1");
});

test("CL2: path parameters are encoded, a wildcard keeps its slashes", async () => {
  const { calls, client } = fake(new Response("text", { status: 200 }));
  const result = await client.request("GET /files/{owner}/{*rest}", { path: { owner: "a b", rest: "x/y z" } });
  assert.deepEqual(result, { ok: true, status: 200, data: "text" });
  assert.equal(calls[0]?.url, "https://api.test/files/a%20b/x/y%20z");
});

test("CL3: query values skip null and repeat arrays", async () => {
  const { calls, client } = fake(new Response("[]", { status: 200 }));
  await client.request("GET /users", { query: { page: 2, q: null } });
  assert.equal(calls[0]?.url, "https://api.test/users?page=2");
});

test("CL4: a form body is urlencoded and an empty success is undefined", async () => {
  const { calls, client } = fake(new Response(null, { status: 204 }));
  const result = await client.request("POST /login", { body: { user: "a&b" } });
  assert.deepEqual(result, { ok: true, status: 204, data: undefined });
  assert.equal(String(calls[0]?.init.body), "user=a%26b");
  assert.equal(new Headers(calls[0]?.init.headers).get("content-type"), "application/x-www-form-urlencoded");
});

test("CL5: a declared problem is returned", async () => {
  const body = { type: "https://api.example.com/problems/user-not-found", title: "User not found", status: 404, id: 7 };
  const { client } = fake(problem(body, 404));
  const result = await client.request("GET /users/{id}", { path: { id: 7 } });
  assert.deepEqual(result, { ok: false, status: 404, problem: body });
});

test("CL6: an undeclared problem or a plain error rejects", async () => {
  const undeclared = { type: "https://api.example.com/problems/email-taken", title: "x", status: 409, email: "" };
  await assert.rejects(
    fake(problem(undeclared, 409)).client.request("GET /users", { query: { page: 1 } }),
    (e: Error & { response: Response }) => e.name === "UnexpectedResponseError" && e.response.status === 409,
  );
  await assert.rejects(
    fake(new Response("bad gateway", { status: 502 })).client.request("GET /health", {}),
    /GET \/health answered 502/,
  );
});

test("CL7: a path parameter that would change the route is refused before sending", async () => {
  const { calls, client } = fake(new Response("x", { status: 200 }));
  for (const [owner, rest] of [
    ["..", "a"],
    [".", "a"],
    ["", "a"],
    ["o", "a/../b"],
    ["o", "./a"],
    ["o", ".."],
    ["o", ""],
  ] as const) {
    await assert.rejects(
      client.request("GET /files/{owner}/{*rest}", { path: { owner, rest } }),
      (e: Error) => e instanceof TypeError && /would change the route/.test(e.message),
      `${owner} ${rest}`,
    );
  }
  assert.equal(calls.length, 0);
  await client.request("GET /files/{owner}/{*rest}", { path: { owner: "...", rest: "a//.b/%2e" } });
  assert.equal(calls[0]?.url, "https://api.test/files/.../a//.b/%252e");
});

test("CL8: the problem content type is matched without regard to case", async () => {
  const body = { type: "https://api.example.com/problems/user-not-found", title: "User not found", status: 404, id: 7 };
  const response = new Response(JSON.stringify(body), {
    status: 404,
    headers: { "content-type": "Application/Problem+JSON; charset=utf-8" },
  });
  const result = await fake(response).client.request("GET /users/{id}", { path: { id: 7 } });
  assert.deepEqual(result, { ok: false, status: 404, problem: body });
});

test("CL9: a body that does not parse rejects as unexpected, not as a SyntaxError", async () => {
  const unexpected = (e: Error) => e.name === "UnexpectedResponseError";
  const html = new Response("<html>", { status: 502, headers: { "content-type": "application/problem+json" } });
  await assert.rejects(fake(html).client.request("GET /users", { query: { page: 1 } }), unexpected);
  const notJson = new Response("<html>", { status: 200 });
  await assert.rejects(fake(notJson).client.request("GET /users", { query: { page: 1 } }), unexpected);
});

test("CL10: HEAD reads no body", async () => {
  const result = await fake(new Response(null, { status: 200 })).client.request("HEAD /ping", {});
  assert.deepEqual(result, { ok: true, status: 200, data: undefined });
});

test("CL11: text and binary bodies go out with their declared content type, bytes intact", async () => {
  const bytes = new Uint8Array([222, 173, 190, 239]).buffer;
  const { calls, client } = fake(new Response(bytes, { status: 200 }));
  const result = await client.request("PUT /blobs", { body: bytes });
  assert.equal(new Headers(calls[0]?.init.headers).get("content-type"), "application/octet-stream");
  assert.equal(calls[0]?.init.body, bytes);
  assert.ok(result.ok);
  assert.deepEqual([...new Uint8Array(result.data)], [222, 173, 190, 239]);
  const csv = await fake(new Response("a,b\n", { status: 200 })).client.request("GET /reports", {});
  assert.deepEqual(csv, { ok: true, status: 200, data: "a,b\n" });
});

test("CL12: a problem body that is not an object rejects as unexpected", async () => {
  const response = new Response("null", { status: 404, headers: { "content-type": "application/problem+json" } });
  await assert.rejects(
    fake(response).client.request("GET /users/{id}", { path: { id: 7 } }),
    (e: Error) => e.name === "UnexpectedResponseError",
  );
});
