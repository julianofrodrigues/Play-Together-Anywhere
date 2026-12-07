import { createApp } from "vue";
import App from "./App.vue";
import { initTheme } from "./composables/useTheme";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/mobile.css";
import { initPlatform } from "./composables/usePlatform";

initPlatform();
initTheme();
createApp(App).mount("#app");
