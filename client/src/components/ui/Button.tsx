import type { ButtonHTMLAttributes } from "react";

type Variant = "primary" | "default" | "ghost" | "danger";
type Size = "md" | "sm";

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: Variant;
  size?: Size;
}

export default function Button({
  variant = "default",
  size = "md",
  className = "",
  ...rest
}: ButtonProps) {
  const base = "af-btn";
  const byVariant =
    variant === "primary"
      ? "af-btn-primary"
      : variant === "ghost"
        ? "af-btn-ghost"
        : variant === "danger"
          ? "af-btn-danger"
          : "";
  const bySize = size === "sm" ? "af-btn-sm" : "";
  return <button className={`${base} ${byVariant} ${bySize} ${className}`.trim()} {...rest} />;
}
