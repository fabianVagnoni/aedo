import { Easing } from "remotion";

export const easeInOut = Easing.inOut(Easing.cubic);
export const easeOut = Easing.out(Easing.cubic);
export const easeIn = Easing.in(Easing.cubic);

/** How far `ms` is from one moment to another, from 0 to 1. */
export const between = (ms: number, fromMs: number, toMs: number) =>
  ms <= fromMs ? 0 : Math.min(1, (ms - fromMs) / (toMs - fromMs));

/** Part of the way from one place to another. */
export const along = (from: number, to: number, part: number) =>
  from + (to - from) * part;

/** Comes in from the frame's edge between two moments, and leaves at a third. */
export type Move = { fromMs: number; inMs: number; outMs: number };

export const LEAVE_MS = 300;

/** 0 outside the frame, 1 in place. */
export function slideIn(ms: number, { fromMs, inMs, outMs }: Move): number {
  return ms < outMs
    ? easeOut(between(ms, fromMs, inMs))
    : 1 - easeIn(between(ms, outMs, outMs + LEAVE_MS));
}
