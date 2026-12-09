// Type-level tests of the generated files: `npm run typecheck` must pass, and every
// `@ts-expect-error` must still be an error.

import { createClient } from "./generated/client.ts";
import type { AnyProblem, CreateUser, Operations } from "./generated/types.ts";

const client = createClient({ baseUrl: "https://api.example.com" });

const user: CreateUser = {
  displayName: "Ada",
  email: "ada@example.com",
  tags: [{ name: "math" }],
  role: "admin",
  labels: { a: 1 },
  contact: { kind: "phone", number: "1", extension: null },
};

export const createUser = async (): Promise<string> => {
  const result = await client.request("POST /users", { body: user });
  if (result.ok) return result.data.display_name;
  // Exhaustive: adding a problem type to the route breaks this switch.
  switch (result.problem.type) {
    case "https://api.example.com/problems/email-taken":
      return result.problem.email;
    case "https://api.example.com/problems/user-not-found":
      return String(result.problem.id);
    case "https://api.example.com/problems/validation-failed":
      return result.problem.errors.map((e) => e.pointer ?? e.parameter ?? "").join(",");
    case "https://api.example.com/problems/malformed-request":
    case "https://api.example.com/problems/payload-too-large":
    case "https://api.example.com/problems/unsupported-media-type":
      return result.problem.title;
    default: {
      const unreachable: never = result.problem;
      return unreachable;
    }
  }
};

export const getUser = async (id: number) => {
  const result = await client.request("GET /users/{id}", { path: { id } });
  return result.ok ? result.data.tags.map((t) => t.name) : result.problem.status;
};

export const misuse = async () => {
  // @ts-expect-error: the route takes a path, not a body
  await client.request("GET /users/{id}", { body: user });
  // @ts-expect-error: not a route
  await client.request("GET /nope", {});
  // @ts-expect-error: `page` is a number
  await client.request("GET /users", { query: { page: "1" } });
  const result = await client.request("GET /users", { query: { page: 1 } });
  if (!result.ok) {
    // @ts-expect-error: GET /users cannot answer email-taken
    const email: string = result.problem.email;
    return email;
  }
  return result.data.length;
};

type Routes = keyof Operations;
export const routes: Routes[] = ["GET /health", "POST /login", "GET /files/{owner}/{*rest}"];
export const anyProblem = (p: AnyProblem): number => p.status;
