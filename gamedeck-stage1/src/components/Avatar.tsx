import { useEffect, useState } from "react";
import type { Profile } from "../lib/types";

/** Someone's picture, or the first letter of their name. Sized by the parent. */
export function Avatar({ profile, className = "" }: { profile: Profile; className?: string }) {
  const [broken, setBroken] = useState(false);
  useEffect(() => setBroken(false), [profile.picture]);
  const letter = [...profile.displayName.trim()][0]?.toUpperCase() ?? "?";
  return (
    <span
      className={`relative block shrink-0 overflow-hidden rounded-full bg-[linear-gradient(140deg,#8a4bff,#ff4fc3)] ${className}`}
    >
      {profile.picture && !broken ? (
        <img
          src={profile.picture}
          alt=""
          draggable={false}
          onError={() => setBroken(true)}
          className="h-full w-full object-cover"
        />
      ) : (
        <svg viewBox="0 0 40 40" aria-hidden="true" className="h-full w-full">
          <text x="20" y="27" textAnchor="middle" fill="#fff" className="title" fontSize="20">
            {letter}
          </text>
        </svg>
      )}
    </span>
  );
}
