// query.ts with a real QueryClient against a fake fetch: `npm test`.

import assert from "node:assert/strict";
import { test } from "node:test";

import { MutationObserver, QueryClient } from "@tanstack/react-query";

import { createClient } from "./generated/client.ts";
import { createQueries, isProblemError, queryKey } from "./generated/query.ts";
import type { CreateUser } from "./generated/types.ts";

const setup = (response: () => Response) => {
  const signals: (AbortSignal | null | undefined)[] = [];
  const fetch = async (_url: string | URL | Request, init?: RequestInit) => {
    signals.push(init?.signal);
    return response();
  };
  const queries = createQueries(createClient({ baseUrl: "https://api.test", fetch }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  return { queries, client, signals };
};

const json = (body: object, status: number, type = "application/json") =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": type } });

const notFound = {
  type: "https://api.example.com/problems/user-not-found",
  title: "User not found",
  status: 404,
  id: 7,
};

test("TQ1: a query resolves to the success body under [operation, input]", async () => {
  const { queries, client, signals } = setup(() => json({ id: 7 }, 200));
  const options = queries.queryOptions("GET /users/{id}", { path: { id: 7 } });
  assert.deepEqual(options.queryKey, ["GET /users/{id}", { path: { id: 7 } }]);
  assert.deepEqual(options.queryKey, queryKey("GET /users/{id}", { path: { id: 7 } }));
  assert.deepEqual(await client.fetchQuery(options), { id: 7 });
  assert.ok(signals[0] instanceof AbortSignal, "TanStack's signal reaches fetch");
});

test("TQ2: a declared problem rejects with a ProblemError carrying it", async () => {
  const { queries, client } = setup(() => json(notFound, 404, "application/problem+json"));
  const error = await client.fetchQuery(queries.queryOptions("GET /users/{id}", { path: { id: 7 } })).then(
    () => assert.fail("resolved"),
    (e: unknown) => e as Error,
  );
  assert.ok(isProblemError(error));
  assert.equal(error.name, "ProblemError");
  assert.equal(error.status, 404);
  assert.deepEqual(error.problem, notFound);
  assert.match(error.message, /GET \/users\/\{id\} answered 404 https:\/\/api\.example\.com\/problems\/user-not-found/);
  assert.equal(client.getQueryState(["GET /users/{id}", { path: { id: 7 } }])?.error, error);
});

test("TQ3: an undeclared response rejects with an UnexpectedResponseError, not a ProblemError", async () => {
  const { queries, client } = setup(() => json({ ...notFound, type: "https://x/other" }, 404, "application/problem+json"));
  const error = await client.fetchQuery(queries.queryOptions("GET /users/{id}", { path: { id: 7 } })).then(
    () => assert.fail("resolved"),
    (e: unknown) => e as Error,
  );
  assert.equal(error.name, "UnexpectedResponseError");
  assert.equal(isProblemError(error), false);
  assert.equal(isProblemError(null), false);
  assert.equal(isProblemError(Object.assign(new Error("x"), { name: "ProblemError" })), false);
});

test("TQ4: a mutation sends its input and reports a declared problem as its error", async () => {
  const taken = {
    type: "https://api.example.com/problems/email-taken",
    title: "Email already registered",
    status: 409,
    email: "ada@example.com",
  };
  let ok = true;
  const { queries, client } = setup(() => (ok ? json({ id: 1 }, 201) : json(taken, 409, "application/problem+json")));
  const options = queries.mutationOptions("POST /users");
  assert.deepEqual(options.mutationKey, ["POST /users"]);
  const observer = new MutationObserver(client, options);
  const body: CreateUser = {
    displayName: "Ada",
    email: "ada@example.com",
    tags: [],
    role: "admin",
    labels: {},
    contact: { kind: "phone", number: "1", extension: null },
  };
  assert.deepEqual(await observer.mutate({ body }), { id: 1 });
  ok = false;
  await assert.rejects(observer.mutate({ body }));
  const error = observer.getCurrentResult().error;
  assert.ok(isProblemError(error));
  assert.deepEqual(error.problem, taken);
});

test("TQ5: an operation without a success body resolves to null, which TanStack Query accepts", async () => {
  const { queries, client } = setup(() => new Response(null, { status: 200 }));
  assert.equal(await client.fetchQuery(queries.queryOptions("HEAD /ping", {})), null);
  assert.equal(client.getQueryState(["HEAD /ping", {}])?.status, "success");
});
