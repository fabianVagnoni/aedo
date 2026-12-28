/** The mouse pointer, its tip at x, y. */
export const Pointer: React.FC<{ x: number; y: number; size?: number }> = ({
  x,
  y,
  size = 60,
}) => (
  <svg
    width={size}
    height={(size * 36) / 26}
    viewBox="0 0 26 36"
    style={{ position: "absolute", left: x - 4, top: y - 4 }}
  >
    <path
      d="M2 2v26l6.5-6 4.4 10.6 5-2.1L13.6 20H23z"
      fill="#111"
      stroke="#fff"
      strokeWidth={2}
      strokeLinejoin="round"
    />
  </svg>
);
