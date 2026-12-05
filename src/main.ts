import { createApp } from "vue";
import App from "./App.vue";
import { initTheme } from "./composables/useTheme";
import "./styles/tokens.css";
import "./styles/base.css";

initTheme();
createApp(App).mount("#app");
