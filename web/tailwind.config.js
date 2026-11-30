/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        ink: "#f4f0eb",
        quiet: "#9a9ba7",
        shell: "#111318",
        panel: "#181a22",
        raised: "#20232d",
        line: "#2a2d38",
        blush: "#e4a48f",
        blushSoft: "#f4c5b4",
      },
      boxShadow: {
        soft: "0 14px 45px rgba(0, 0, 0, .22)",
      },
      borderRadius: {
        cozy: "1.35rem",
      },
    },
  },
  plugins: [],
};
