import type { ButtonHTMLAttributes } from "react";

type Variant = "primary" | "ghost";

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: Variant;
}

export default function Button({ variant = "primary", className = "", ...rest }: ButtonProps) {
  const base = "af-btn";
  const byVariant = variant === "primary" ? "af-btn-primary" : "af-btn-ghost";
  return <button className={`${base} ${byVariant} ${className}`} {...rest} />;
}
