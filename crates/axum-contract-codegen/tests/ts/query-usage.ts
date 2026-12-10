// Type-level tests of query.ts with @tanstack/react-query: `npm run typecheck` must pass, and every
// `@ts-expect-error` must still be an error. Hooks are only type-checked here, never called.

import { QueryClient, useMutation, useQuery, useSuspenseQuery } from "@tanstack/react-query";

import { createClient } from "./generated/client.ts";
import { createQueries, isProblemError, queryKey } from "./generated/query.ts";
import type { CreateUser, User } from "./generated/types.ts";

const queries = createQueries(createClient({ baseUrl: "https://api.example.com" }));

export const useUser = (id: number): string => {
  const { data, error } = useQuery(queries.queryOptions("GET /users/{id}", { path: { id } }));
  if (data) return data.display_name;
  if (!isProblemError(error)) return error?.message ?? "loading";
  // Exhaustive: adding a problem type to the route breaks this switch.
  switch (error.problem.type) {
    case "https://api.example.com/problems/user-not-found":
      return String(error.problem.id);
    case "https://api.example.com/problems/email-taken":
    case "https://api.example.com/problems/server-misconfigured":
    case "https://api.example.com/problems/validation-failed":
      return error.problem.title;
    default: {
      const unreachable: never = error.problem;
      return unreachable;
    }
  }
};

export const useSuspenseUser = (id: number): User =>
  useSuspenseQuery(queries.queryOptions("GET /users/{id}", { path: { id } })).data;

export const useCreateUser = (body: CreateUser) => {
  const mutation = useMutation(queries.mutationOptions("POST /users"));
  mutation.mutate({ body });
  // @ts-expect-error: POST /users takes a body
  mutation.mutate({ path: { id: 1 } });
  if (isProblemError(mutation.error) && mutation.error.problem.type === "https://api.example.com/problems/email-taken") {
    return mutation.error.problem.email;
  }
  return mutation.data?.display_name;
};

export const misuse = () => {
  // @ts-expect-error: the route takes a path
  queries.queryOptions("GET /users/{id}", { path: { id: "1" } });
  // @ts-expect-error: not a route
  queries.queryOptions("GET /nope", {});
  const { error } = useQuery(queries.queryOptions("GET /users", { query: { page: 1 } }));
  // @ts-expect-error: narrow with isProblemError first
  void error?.problem;
  if (isProblemError(error)) {
    // @ts-expect-error: GET /users cannot answer email-taken
    const email: string = error.problem.email;
    return email;
  }
  return undefined;
};

export const bodiless = async (client: QueryClient) => {
  const pinged: null = await client.fetchQuery(queries.queryOptions("HEAD /ping", {}));
  // @ts-expect-error: a binary body cannot be told apart in a query key; use mutationOptions
  queries.queryOptions("PUT /blobs", { body: new ArrayBuffer(1) });
  useMutation(queries.mutationOptions("PUT /blobs")).mutate({ body: new ArrayBuffer(1) });
  return pinged;
};

export const withClient = async (client: QueryClient, id: number) => {
  const options = queries.queryOptions("GET /users/{id}", { path: { id } });
  const user: User = await client.fetchQuery(options);
  const cached: User | undefined = client.getQueryData(options.queryKey);
  await client.invalidateQueries({ queryKey: ["GET /users/{id}"] });
  const key: readonly ["GET /users/{id}", { path: { id: number } }] = queryKey("GET /users/{id}", { path: { id } });
  return [user, cached, key];
};
