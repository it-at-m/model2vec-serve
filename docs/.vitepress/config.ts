import { defineConfig } from 'vitepress';

export default defineConfig({
  title: 'model2vec-serve',
  description: 'Lightweight OpenAI and TEI compatible embeddings server for model2vec models',
  base: '/model2vec-serve/',
  cleanUrls: true,
  lastUpdated: true,
  appearance: 'dark',

  head: [
    ['link', { rel: 'icon', type: 'image/png', href: '/model2vec-serve/model2vec_logo.png' }],
  ],

  themeConfig: {
    logo: { src: '/model2vec_logo.png', alt: 'model2vec logo' },

    nav: [
      { text: 'Home', link: '/' },
      { text: 'Guide', link: '/introduction' },
      { text: 'API', link: '/api/openai' },
      { text: 'Deployment', link: '/deployment/docker' },
    ],

    sidebar: [
      {
        text: 'Guide',
        items: [
          { text: 'Introduction', link: '/introduction' },
          { text: 'Getting Started', link: '/getting-started' },
          { text: 'Models', link: '/models' },
          { text: 'Configuration', link: '/configuration' },
          { text: 'Architecture', link: '/architecture' },
          { text: 'Development', link: '/development' },
        ],
      },
      {
        text: 'API Reference',
        items: [
          { text: 'OpenAI Embeddings', link: '/api/openai' },
          { text: 'TEI Compatibility', link: '/api/tei' },
          { text: 'Sparse Retrieval', link: '/api/sparse' },
          { text: 'Health & Metrics', link: '/api/health-and-metrics' },
          { text: 'Errors', link: '/api/errors' },
        ],
      },
      {
        text: 'Deployment',
        items: [
          { text: 'Docker', link: '/deployment/docker' },
          { text: 'Docker Compose', link: '/deployment/compose' },
          { text: 'Helm', link: '/deployment/helm' },
        ],
      },
    ],

    socialLinks: [
      { icon: 'github', link: 'https://github.com/it-at-m/model2vec-serve' },
    ],

    footer: {
      message: 'Powered by model2vec',
    },

    editLink: {
      pattern: 'https://github.com/it-at-m/model2vec-serve/edit/main/docs/:path',
      text: 'Edit this page on GitHub',
    },

    search: {
      provider: 'local',
    },
  },
});
