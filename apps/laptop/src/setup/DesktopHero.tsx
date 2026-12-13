import { type FrameRate } from "./desktop";
import { SetupIcon } from "./SetupIcon";

// One static illustration shared by both screens. No preview or frame data.
function DeviceArt() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 400 180"
      className="pointer-events-none absolute inset-y-0 right-0 hidden h-full w-[48%] sm:block forced-colors:hidden"
      preserveAspectRatio="xMaxYMid meet"
    >
      <defs>
        <linearGradient id="sky" x2="0" y2="1">
          <stop stopColor="#0d1b50" />
          <stop offset=".45" stopColor="#166da4" />
          <stop offset=".72" stopColor="#89efdc" />
        </linearGradient>
        <linearGradient id="ribbon" x2=".18" y2="1">
          <stop stopColor="#10edbf" stopOpacity="0" />
          <stop offset=".8" stopColor="#35fddd" stopOpacity=".73" />
          <stop offset="1" stopColor="#bafbf2" />
        </linearGradient>
        <radialGradient id="mist">
          <stop stopColor="#62ffee" stopOpacity=".5" />
          <stop offset="1" stopColor="#36bceb" stopOpacity="0" />
        </radialGradient>
        <linearGradient id="water" x2="0" y2="1">
          <stop stopColor="#62e5db" />
          <stop offset="1" stopColor="#104788" />
        </linearGradient>
        <linearGradient id="hardware" x2=".75" y2="1">
          <stop stopColor="#bcf9ff" />
          <stop offset=".45" stopColor="#7592ad" />
          <stop offset="1" stopColor="#314964" />
        </linearGradient>
        <pattern id="stars" width="56" height="31" patternUnits="userSpaceOnUse" fill="#fff">
          <circle cx="7" cy="3" r=".7" />
          <circle cx="15" cy="24" r=".45" />
          <circle cx="37" cy="14" r=".5" />
          <circle cx="49" cy="6" r=".35" />
        </pattern>
        <path id="fir" d="M0-22 4-13 2-14 6-7 4-8 8 0H-8L-4-8-6-7-2-14-4-13Z" />
        <clipPath id="screen">
          <rect width="240" height="135" rx="3" />
        </clipPath>
        <g id="aurora" clipPath="url(#screen)">
          <rect width="240" height="135" fill="url(#sky)" />
          <path fill="url(#ribbon)" d="M0 64C71 21 86 69 175 0H0Z" />
          <path fill="url(#ribbon)" opacity=".7" d="M0 43C60 21 96 50 135 0H0Z" />
          <path fill="url(#ribbon)" d="M85 52C140 53 157 12 240 3V0h-47Z" />
          <path fill="url(#stars)" d="M0 0h240v72H0z" />
          <path
            fill="#fff"
            d="m60 12 1 3 3 1-3 1-1 3-1-3-3-1 3-1zm93 20 .7 2.3 2.3.7-2.3.7L153 38l-.7-2.3-2.3-.7 2.3-.7z"
          />
          <circle cx="134" cy="60" r="13" fill="#fff8d8" />
          <path
            fill="#4a8cc7"
            d="M0 74 40 56 52 62 80 46 95 61 108 54 138 75 174 47 199 67 220 54 240 63v34H0Z"
          />
          <path
            fill="#d0fffc"
            d="m49 64 31-18 15 15-10-6-2 3-4-6-12 11 3-7Zm57-9 2-1 13 9-9-3-4-3-6 3Zm46 10 22-18 24 19-17-10 1 4-8-8-4 9-1-5Z"
          />
          <path fill="#20578f" d="M0 74 29 43 63 77 83 63 112 78 132 82 164 65 192 76 212 49 240 75v20H0Z" />
          <path fill="#81e1ef" d="m9 64 20-21 27 27-21-16 5 11-11-12-5 5 2-6Zm61 7 13-8 13 7-12-3-4 3 1-3Z" />
          <path fill="#123565" d="M0 48 32 71 42 68 86 84 118 91 146 86 188 73 202 78 240 55v47H0Z" />
          <path fill="url(#water)" d="M0 94h240v41H0z" />
          <path
            fill="#eaffef"
            d="M92 96h74l-39 1Zm24 4 22-1 12 1Zm15 3h22l-16 1Zm-25 4 29-1 7 1Zm14 5 15-2 7 1Z"
          />
          <path fill="#16638c" d="M59 102h41l-26 1Zm73 15h34l-23 1Zm-50 6 32-1 6 2Zm17-11h16l-3 1Z" />
          <g fill="#071d44">
            <path d="M0 66 44 82 65 94 102 98 0 101Zm240 8-26 11-28 7-14 3 68 1Z" />
            <use href="#fir" transform="translate(24 84) scale(.8)" />
            <use href="#fir" transform="translate(34 86) scale(.45)" />
            <use href="#fir" transform="translate(46 91) scale(.7)" />
            <use href="#fir" transform="translate(54 94) scale(.55)" />
            <use href="#fir" transform="translate(63 96) scale(.35)" />
            <use href="#fir" transform="translate(193 94) scale(.45)" />
            <use href="#fir" transform="translate(201 93) scale(.65)" />
            <use href="#fir" transform="translate(212 89) scale(.75)" />
          </g>
          <g fill="#041532">
            <path d="M0 86 34 97 48 109 68 113 113 135H0Zm240 3-35 22-29 5-20 19h84Z" />
            <use href="#fir" transform="translate(12 109) scale(2.4)" />
            <use href="#fir" transform="translate(24 113) scale(1.7)" />
            <use href="#fir" transform="translate(35 118) scale(1.25)" />
            <use href="#fir" transform="translate(57 121) scale(1.55)" />
            <use href="#fir" transform="translate(72 125) scale(.9)" />
            <use href="#fir" transform="translate(207 125) scale(1.8)" />
            <use href="#fir" transform="translate(225 114) scale(2.3)" />
          </g>
        </g>
      </defs>
      <ellipse cx="198" cy="90" rx="195" ry="125" fill="url(#mist)" />
      <ellipse cx="214" cy="157" rx="174" ry="10" fill="#020919" opacity=".65" />
      <path d="M136 125h30l6 27h-42Z" fill="url(#hardware)" />
      <path d="M109 150h82l6 4v2h-94v-2Z" fill="url(#hardware)" />
      <rect
        x="36"
        y="13"
        width="228"
        height="128"
        rx="8"
        stroke="url(#hardware)"
        strokeWidth="2"
        fill="#071327"
      />
      <use href="#aurora" transform="translate(42 19) scale(.9 .85)" />
      <circle cx="150" cy="137" r="1" fill="#74f6e1" />
      <rect
        x="193"
        y="59"
        width="174"
        height="100"
        rx="7"
        stroke="url(#hardware)"
        strokeWidth="2"
        fill="#071327"
      />
      <use href="#aurora" transform="translate(198 64) scale(.68 .66)" />
      <path fill="url(#hardware)" d="M179 155h202q0 9-12 9H191q-12 0-12-9Z" />
      <path fill="#314964" d="M262 155h36l-3 3h-30Z" />
    </svg>
  );
}

export function DesktopHero({ host, fps, mbps }: { host: boolean; fps: FrameRate; mbps: number }) {
  return (
    <div className="relative overflow-hidden rounded-2xl bg-linear-to-br from-[#08162e] via-[#0c2747] to-[#06465e] px-5 py-[calc(0.5rem+var(--desktop-spacing))] text-white shadow-sm sm:px-6 dark:ring-1 dark:ring-inset dark:ring-sky-300/20 forced-colors:border">
      <DeviceArt />
      <div className="relative sm:w-[54%]">
        <p className="flex items-center gap-2 text-xs font-bold tracking-widest text-teal-200 uppercase">
          <SetupIcon name="view" /> View only · Private LAN
        </p>
        <h1 className="mt-1 text-3xl leading-tight font-bold tracking-tight text-balance sm:text-[2rem]">
          {host ? "Share your desktop" : "Watch your gaming PC"}
        </h1>
        <p className="mt-1 text-sm leading-5 text-slate-200">No audio or remote input</p>
        <p className="mt-1 text-sm font-medium text-teal-100">
          GDI player · {fps} fps target · {mbps} Mbps target
        </p>
      </div>
    </div>
  );
}
