import React, { useId } from "react";
import { motion } from "motion/react";
import { SPRING_SNAPPY } from "../lib/motion";

interface BrandMarkProps {
  size?: number;
}

export const BrandMark: React.FC<BrandMarkProps> = ({ size = 24 }) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 28 28"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    aria-hidden="true"
  >
    <rect
      x="1.5"
      y="1.5"
      width="25"
      height="25"
      rx="7.5"
      fill="#171A22"
      stroke="rgba(255,255,255,0.12)"
      strokeWidth="1.2"
    />
    <path
      d="M14 6.75L20.5 19.75H16.85L14 13.75L11.15 19.75H7.5L14 6.75Z"
      fill="#ECEEF2"
    />
    <circle cx="14" cy="18.75" r="1.75" fill="#6B8AFF" />
  </svg>
);

interface SwitchProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  ariaLabel: string;
  disabled?: boolean;
}

export const Switch: React.FC<SwitchProps> = ({
  checked,
  onChange,
  ariaLabel,
  disabled = false,
}) => (
  <motion.button
    type="button"
    role="switch"
    aria-checked={checked}
    aria-label={ariaLabel}
    disabled={disabled}
    whileTap={disabled ? undefined : { scale: 0.94 }}
    onClick={() => !disabled && onChange(!checked)}
    className={`relative inline-flex h-6 w-11 shrink-0 items-center rounded-full p-1 transition-colors duration-150 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#6B8AFF] ${
      disabled ? "cursor-not-allowed opacity-40" : "cursor-pointer"
    } ${checked ? "justify-end bg-[#6B8AFF]" : "justify-start bg-[#262932]"}`}
  >
    <motion.span
      layout
      transition={SPRING_SNAPPY}
      className="inline-block h-4 w-4 rounded-full bg-white shadow-sm"
    />
  </motion.button>
);

interface SegmentedOption<T extends string | number> {
  value: T;
  label: string;
}

interface SegmentedControlProps<T extends string | number> {
  options: SegmentedOption<T>[];
  value: T;
  onChange: (value: T) => void;
  ariaLabel: string;
  fullWidth?: boolean;
}

export function SegmentedControl<T extends string | number>({
  options,
  value,
  onChange,
  ariaLabel,
  fullWidth = false,
}: SegmentedControlProps<T>) {
  const groupId = useId();

  return (
    <div
      role="radiogroup"
      aria-label={ariaLabel}
      className={`inline-flex items-center gap-1 rounded-xl bg-[#101116] p-1 border border-white/[0.06] ${
        fullWidth ? "w-full" : ""
      }`}
    >
      {options.map((opt) => {
        const active = opt.value === value;
        return (
          <button
            key={String(opt.value)}
            type="button"
            role="radio"
            aria-checked={active}
            onClick={() => onChange(opt.value)}
            className={`relative cursor-pointer whitespace-nowrap shrink-0 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors duration-150 ${
              fullWidth ? "flex-1 text-center" : ""
            } ${
              active ? "text-[#F4F6FA]" : "text-[#8B90A0] hover:text-[#D1D5E0]"
            }`}
          >
            {active && (
              <motion.span
                layoutId={`seg-active-${groupId}`}
                transition={SPRING_SNAPPY}
                className="absolute inset-0 rounded-lg bg-[#22252F]"
                aria-hidden="true"
              />
            )}
            <span className="relative z-10">{opt.label}</span>
          </button>
        );
      })}
    </div>
  );
}
