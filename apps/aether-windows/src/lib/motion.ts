export const EASE_SMOOTH = [0.16, 1, 0.3, 1] as const;

export const SPRING_SNAPPY = {
  type: "spring" as const,
  stiffness: 480,
  damping: 36,
  mass: 0.75,
};

export const modalBackdropVariants = {
  hidden: { opacity: 0 },
  visible: { opacity: 1, transition: { duration: 0.16, ease: EASE_SMOOTH } },
  exit: { opacity: 0, transition: { duration: 0.14, ease: EASE_SMOOTH } },
};

export const modalPanelVariants = {
  hidden: { opacity: 0, scale: 0.965, y: 10 },
  visible: {
    opacity: 1,
    scale: 1,
    y: 0,
    transition: { duration: 0.2, ease: EASE_SMOOTH },
  },
  exit: {
    opacity: 0,
    scale: 0.975,
    y: 6,
    transition: { duration: 0.14, ease: EASE_SMOOTH },
  },
};

export const viewTransitionVariants = {
  hidden: { opacity: 0, y: 8 },
  visible: {
    opacity: 1,
    y: 0,
    transition: { duration: 0.2, ease: EASE_SMOOTH },
  },
  exit: {
    opacity: 0,
    y: -4,
    transition: { duration: 0.12, ease: EASE_SMOOTH },
  },
};
