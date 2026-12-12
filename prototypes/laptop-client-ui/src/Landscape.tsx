// Fixed coordinates keep the tree line identical across renders. Each tuple
// places the base of a pine and scales the same small silhouette.
function Pines({ trees }: { trees: [number, number, number][] }) {
  return trees.map(([x, y, scale]) => (
    <use key={x} href="#pine" transform={`translate(${x} ${y}) scale(${scale})`} />
  ));
}

type LandscapeProps = {
  active: boolean;
  portrait?: boolean;
  className?: string;
};

export function Landscape({ active, portrait = false, className = "absolute inset-0 -z-1" }: LandscapeProps) {
  return (
    <svg
      className={`size-full ${active ? "artwork forced-color-adjust-none" : "backdrop forced-colors:hidden"} ${className}`}
      aria-hidden="true"
      viewBox={portrait ? "455 0 395 500" : "0 0 1000 500"}
      preserveAspectRatio={portrait ? "xMidYMid slice" : "xMaxYMid slice"}
    >
      <defs>
        <linearGradient id="sky" x2="0" y2="1">
          <stop stopColor="var(--zenith)" />
          <stop offset=".42" stopColor="var(--sky)" />
          <stop offset=".66" stopColor="var(--horizon)" />
        </linearGradient>
        <linearGradient id="lights" x2="0" y2="1">
          <stop stopColor="var(--light)" stopOpacity="0" />
          <stop offset=".6" stopColor="var(--glow)" stopOpacity=".4" />
          <stop offset="1" stopColor="var(--light)" />
        </linearGradient>
        <radialGradient id="halo">
          <stop stopColor="var(--sun)" stopOpacity=".96" />
          <stop offset="1" stopColor="var(--sun)" stopOpacity="0" />
        </radialGradient>
        <linearGradient id="lake" x2="0" y2="1">
          <stop stopColor="var(--glow)" />
          <stop offset="1" stopColor="var(--ridge)" />
        </linearGradient>
        <linearGradient id="hills" x2="0" y2="1">
          <stop stopColor="var(--peaks)" />
          <stop offset="1" stopColor="var(--glow)" />
        </linearGradient>
        <filter id="diffuse" x="-30%" y="-50%" width="160%" height="200%">
          <feGaussianBlur stdDeviation="17" />
        </filter>
        <pattern id="stars" width="297" height="133" patternUnits="userSpaceOnUse" fill="#fff">
          <circle cx="92" cy="17" r="1.25" />
          <circle cx="122" cy="95" r=".7" />
          <circle cx="55" cy="112" r=".8" />
          <circle cx="231" cy="52" r="1.2" />
          <circle cx="195" cy="88" r=".9" />
          <circle cx="163" cy="37" r=".75" />
          <circle cx="20" cy="63" r=".85" />
          <circle cx="267" cy="19" r=".8" />
        </pattern>
        <path
          id="pine"
          d="M0-100 -6-76 -3-78 -10-63 -5-65 -13-51 -7-53 -17-36 -10-39 -20-21 -12-24 -24-8 -2-12 -2 0 2 0 2-12 22-8 12-23 19-21 10-39 16-36 7-53 13-51 5-65 10-63 3-78 6-76Z"
        />
      </defs>

      <rect width="1000" height="500" fill="url(#sky)" />
      <g filter="url(#diffuse)">
        <path
          fill="url(#lights)"
          d="M-50 13Q350 115 620-120L1170-90C750 36 818 130 552 139S246 116-50 335Z"
        />
        <path
          fill="var(--glow)"
          d="M-50 347C307 71 518 229 715 77Q815 3 968-56Q819 33 747 105C543 246 340 112-50 347Z"
        />
      </g>
      <path
        fill="url(#lights)"
        opacity=".45"
        d="M100 260C310 94 565 217 752 66Q816 10 981-29C884 3 836 34 754 91C593 210 324 107 100 260Z"
      />
      <rect width="1000" height="242" fill="url(#stars)" opacity=".72" />
      <path
        d="m502 79 1.4 5.6L509 86l-5.6 1.4L502 93l-1.4-5.6L495 86l5.6-1.4ZM901 109l1 4 4 1-4 1-1 4-1-4-4-1 4-1Z"
        fill="#fff"
      />
      <circle cx="777" cy="211" r="158" fill="url(#halo)" />
      <circle cx="777" cy="211" r="50" fill="var(--sun)" />
      <path
        fill="var(--sun)"
        opacity=".44"
        d="m481 223 122-6 28 2 48 4Zm344-41 139-8 36 7Zm-96 60 42-4 71-2 76 5Z"
      />

      <path
        fill="url(#hills)"
        d="M0 245 90 208 145 252 249 219 272 230 332 196 350 187 404 234 436 212 474 241 519 223 540 197 574 217 584 214 608 235 627 241 678 274 696 263 715 269 742 246 752 244 793 216 831 245 853 254 953 192 1000 218V373H0Z"
      />
      <path
        fill="var(--horizon)"
        opacity=".7"
        d="m540 197-9 24-19 6-25 16 32-20Zm0 0 34 20 10-3 24 21-27-13-7 3ZM793 216l-12 11-2 9-27 8Z"
      />
      <path
        fill="var(--peaks)"
        opacity=".8"
        d="M0 219 120 262 181 222 235 255 274 240 312 266 382 235 448 256 491 239 561 273 583 277 650 309 708 282 734 283 765 271 797 268 854 234 896 207 930 228 1000 173V374H0Z"
      />
      <path
        fill="var(--ridge)"
        opacity=".7"
        d="M0 191 364 289 436 268 470 281 511 284 619 322 682 334 729 319 769 315 826 296 911 246 962 239 1000 218V383H0Z"
      />

      <rect y="352" width="1000" height="148" fill="url(#lake)" />
      <ellipse cx="777" cy="352" rx="145" ry="138" fill="url(#halo)" />
      <path
        fill="var(--sun)"
        d="m714 356 63-2 58 2-54 2Zm27 6 46-3 28 3Zm9 9 44-3 32 2Zm18 9 20-2 30 3Zm-51 9 54-3 21 3Zm46 12 27-4 11 2Zm-25 9 24-2 14 2Z"
      />
      <path
        fill="var(--ridge)"
        opacity=".5"
        d="M563 360h162l-45 3Zm31 25h88l-48 3Zm63-13h108l-62 2Zm31 43h55l-44 2Zm-43-14h44l-35 3Zm13 37h123l-96 5Z"
      />

      <g fill="var(--ridge)">
        <path d="M0 140 133 210 200 217 262 246 299 278 385 291 421 304 470 311 557 350 642 363 377 373 0 370ZM1000 242 950 258 861 324 795 345 752 351 1000 356Z" />
        <Pines
          trees={[
            [423, 314, 0.32],
            [433, 319, 0.23],
            [445, 324, 0.36],
            [460, 324, 0.22],
            [477, 329, 0.39],
            [486, 330, 0.3],
            [499, 338, 0.26],
            [509, 338, 0.17],
            [515, 341, 0.2],
            [525, 345, 0.26],
            [550, 352, 0.18],
            [563, 356, 0.21],
            [574, 359, 0.15],
            [841, 334, 0.2],
            [851, 331, 0.24],
            [857, 331, 0.19],
            [866, 326, 0.29],
            [879, 316, 0.19],
            [885, 317, 0.3],
            [896, 310, 0.37],
            [907, 310, 0.5],
          ]}
        />
      </g>
      <g fill="var(--shore)">
        <path d="M0 237 293 315 327 326 371 328 418 357 537 387 593 408 526 419 0 460ZM1000 267 967 299 933 309 892 348 820 365 964 372 1000 371Z" />
        <Pines
          trees={[
            [348, 340, 0.73],
            [366, 344, 0.5],
            [384, 352, 0.58],
            [395, 357, 0.8],
            [415, 363, 0.42],
            [435, 379, 0.65],
            [457, 377, 0.48],
            [469, 384, 0.53],
            [489, 385, 0.32],
            [510, 387, 0.46],
            [519, 388, 0.29],
            [891, 356, 0.47],
            [906, 351, 0.57],
            [926, 337, 0.87],
            [939, 327, 0.51],
            [955, 316, 0.73],
            [971, 306, 0.67],
          ]}
        />
      </g>
      {active &&
        (portrait ? (
          <g fill="var(--forest)">
            <path d="M383 303 511 353 574 336 609 330 646 332 660 351 698 360 652 366 690 389 617 411 587 500H383Z" />
            <Pines
              trees={[
                [458, 350, 0.92],
                [474, 346, 0.68],
                [497, 354, 0.42],
                [513, 355, 0.55],
                [534, 350, 0.29],
                [548, 349, 0.57],
                [559, 344, 0.38],
                [579, 338, 0.43],
                [651, 349, 0.41],
                [669, 356, 0.27],
              ]}
            />
            <g transform="translate(908 42) scale(-.8 .8)">
              <Beacon />
            </g>
          </g>
        ) : (
          <Beacon />
        ))}
      <g fill="var(--forest)">
        <path d="M0 326 91 348 158 344 182 369 252 384 289 402 409 423 443 442 485 445 501 457 559 471 614 500H0ZM1000 345 967 368 932 378 902 397 864 401 831 417 800 425 726 471 626 500H1000Z" />
        <Pines
          trees={[
            [72, 373, 2.4],
            [113, 370, 1.9],
            [148, 373, 1.24],
            [163, 375, 1.8],
            [190, 389, 0.7],
            [209, 391, 0.98],
            [243, 401, 1.3],
            [282, 418, 0.87],
            [300, 421, 1.1],
            [317, 424, 0.65],
            [370, 432, 0.81],
            [396, 433, 0.46],
            [410, 441, 0.61],
            [804, 439, 0.52],
            [830, 425, 0.78],
            [849, 422, 0.48],
            [862, 416, 0.66],
            [878, 411, 1.12],
            [901, 403, 0.94],
            [933, 393, 1.73],
            [967, 391, 1.31],
            [993, 378, 2.12],
          ]}
        />
      </g>
    </svg>
  );
}

// The synthetic preview and optional profile screens share this lighthouse.
function Beacon() {
  return (
    <>
      <linearGradient id="beam">
        <stop stopColor="#fff3b7" stopOpacity=".6" />
        <stop offset="1" stopColor="#fff3b7" stopOpacity="0" />
      </linearGradient>
      <path d="M349 274 740 187V261L349 286Z" fill="url(#beam)" />
      <circle cx="349" cy="281" r="81" fill="url(#halo)" />
      <path
        fill="var(--forest)"
        d="M325 362 334 294H327V287H335V270H328L347 255V247H351V255L370 270H363V287H371V294H364L373 362Z"
      />
      <path fill="#fff5c3" d="M339 272h20v13h-20ZM354 309h5v9h-5ZM356 334h5v9h-5Z" />
      <path fill="var(--glow)" opacity=".55" d="M358 297h5l9 65h-5Z" />
      <path
        fill="var(--forest)"
        d="M275 362 289 352 315 352 327 345 369 345 394 361 426 366 478 385 407 408 373 442H266Z"
      />
      <path fill="#ffefb0" opacity=".66" d="M552 376h56l-29 3Zm50 6h82l-54 3Zm-38 10h52l-29 2Z" />
    </>
  );
}
