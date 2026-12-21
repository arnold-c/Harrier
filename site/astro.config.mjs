// Harrier's documentation site: Astro + Starlight, served as static assets
// by a Cloudflare Worker at https://harrier.callumarnold.com (wrangler.jsonc).
import starlight from "@astrojs/starlight";
import { defineConfig } from "astro/config";

export default defineConfig({
  site: "https://harrier.callumarnold.com",
  trailingSlash: "always",
  // Let the dev server answer through `tailscale serve`: a leading dot
  // matches any *.ts.net host, so no tailnet name is committed.
  server: { allowedHosts: [".ts.net"] },
  integrations: [
    starlight({
      title: "Harrier",
      description: "A macOS training log for mixed endurance and strength training.",
      logo: { src: "./src/assets/harrier.svg" },
      favicon: "/favicon.svg",
      social: [{ icon: "github", label: "GitHub", href: "https://github.com/arnold-c/Harrier" }],
      editLink: { baseUrl: "https://github.com/arnold-c/Harrier/edit/main/site/" },
      customCss: ["./src/styles/custom.css"],
      sidebar: [
        {
          label: "Start here",
          items: [
            { label: "Getting started", slug: "getting-started" },
            { label: "The interface", slug: "interface" },
          ],
        },
        { label: "Importing", items: [{ autogenerate: { directory: "importing" } }] },
        { label: "Keeping the library tidy", items: [{ autogenerate: { directory: "library" } }] },
        { label: "Analysis", items: [{ autogenerate: { directory: "analysis" } }] },
        { label: "Charts", items: [{ autogenerate: { directory: "charts" } }] },
        { label: "Planning", items: [{ autogenerate: { directory: "planning" } }] },
        { label: "Several computers", items: [{ autogenerate: { directory: "server" } }] },
      ],
    }),
  ],
});
