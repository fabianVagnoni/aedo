declare module "*.css";

declare module "bun:test" {
  export function test(name: string, run: () => void | Promise<void>): void;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  export function expect(value: unknown): any;
}
