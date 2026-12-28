import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

// The phone loads this from the app itself, so nothing here ever comes from the internet.
export default defineConfig({
  base: './',
  plugins: [react()],
  build: { target: ['es2022', 'chrome105'], cssTarget: 'chrome105', assetsInlineLimit: 0, chunkSizeWarningLimit: 1500 },
})
