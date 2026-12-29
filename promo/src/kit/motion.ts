import { Easing } from "remotion";

export const easeInOut = Easing.inOut(Easing.cubic);
export const easeOut = Easing.out(Easing.cubic);

/** How far `ms` is from one moment to another, from 0 to 1. */
export const between = (ms: number, fromMs: number, toMs: number) =>
  Math.min(1, Math.max(0, (ms - fromMs) / (toMs - fromMs)));

/** Comes in from the frame's edge between two moments, and leaves at a third. */
export type Move = { fromMs: number; inMs: number; outMs: number };

export const LEAVE_MS = 300;

/** 0 outside the frame, 1 in place. */
export function slideIn(ms: number, { fromMs, inMs, outMs }: Move): number {
  return ms < outMs
    ? easeOut(between(ms, fromMs, inMs))
    : 1 - Easing.in(Easing.cubic)(between(ms, outMs, outMs + LEAVE_MS));
}
