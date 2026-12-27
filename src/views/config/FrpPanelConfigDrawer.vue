<script lang="ts" setup>
import { useFrpcDesktopStore } from "@/store/frpcDesktop";
import { useTunnelStore } from "@/store/tunnel";
import { on, send } from "@/utils/ipcUtils";
import { useDebounceFn } from "@vueuse/core";
import { ElMessage, ElMessageBox, FormInstance, FormRules } from "element-plus";
import _ from "lodash";
import {
  computed,
  nextTick,
  onMounted,
  onUnmounted,
  reactive,
  ref,
  watch
} from "vue";
import { useI18n } from "vue-i18n";
import { ipcRouters } from "@/core/IpcRouter";
import router from "@/router";
import TunnelSettings from "./TunnelSettings.vue";

const drawerVisible = defineModel<boolean>({ required: true });
const props = defineProps<{
  tunnel: Pick<TunnelSummary, "id" | "name" | "autoStart"> | null;
}>();

type FrpPanelEditorData = FrpPanelSettings & {
  instanceName: string;
  autoStart: boolean;
};

const { t } = useI18n();
const frpcDesktopStore = useFrpcDesktopStore();
const tunnelStore = useTunnelStore();
const tunnelName = computed(
  () =>
    tunnelStore.tunnels.find(item => item.id === props.tunnel?.id)?.name ??
    props.tunnel?.name ??
    ""
);

const defaultFormData = (tunnelId = ""): FrpPanelEditorData => ({
  tunnelId,
  instanceName: "",
  autoStart: false,
  frppVersion: null,
  customFrppPath: "",
  clientId: "",
  clientSecret: "",
  rpcUrl: "",
  apiUrl: ""
});

const formData = ref<FrpPanelEditorData>(defaultFormData());
const formRef = ref<FormInstance>();
const activeTab = ref("instance");
const loading = ref(false);
const saving = ref(false);
const formDirty = ref(false);
/** 二选一的界面状态：保存时清空未选中的一项 */
const binarySource = ref<"downloaded" | "custom">("downloaded");
let hydratingForm = true;
const listenerCleanups: Array<() => void> = [];

const rules = reactive<FormRules>({
  instanceName: [
    {
      validator: (_rule: any, value: string, callback: any) => {
        const name = (value ?? "").trim();
        callback(
          name.length > 0 && name.length <= 64
            ? undefined
            : new Error(t("tunnel.prompt.nameInvalid"))
        );
      },
      trigger: "blur"
    }
  ],
  clientId: [
    {
      required: true,
      message: t("tunnel.frpPanel.clientId.placeholder"),
      trigger: "blur"
    }
  ],
  clientSecret: [
    {
      required: true,
      message: t("tunnel.frpPanel.clientSecret.placeholder"),
      trigger: "blur"
    }
  ],
  rpcUrl: [
    {
      required: true,
      message: t("tunnel.frpPanel.rpcUrl.placeholder"),
      trigger: "blur"
    }
  ],
  apiUrl: [
    {
      required: true,
      message: t("tunnel.frpPanel.apiUrl.placeholder"),
      trigger: "blur"
    }
  ],
  customFrppPath: [
    {
      validator: (_rule: any, value: string, callback: any) => {
        if (binarySource.value === "custom" && !value?.trim()) {
          callback(new Error(t("tunnel.frpPanel.customPath.placeholder")));
        } else {
          callback();
        }
      },
      trigger: ["blur", "change"]
    }
  ]
});

watch(
  formData,
  () => {
    if (!hydratingForm) formDirty.value = true;
  },
  { deep: true }
);

watch(binarySource, () => {
  if (!hydratingForm) formDirty.value = true;
  formRef.value?.clearValidate(["customFrppPath"]);
});

/** 已下载版本被删除后，清空失效的选择 */
const checkAndResetVersion = () => {
  const current = formData.value.frppVersion;
  if (
    current != null &&
    !frpcDesktopStore.downloadedFrpPanelVersions.some(
      item => item.githubReleaseId === current
    )
  ) {
    formData.value.frppVersion = null;
  }
};

watch(() => frpcDesktopStore.downloadedFrpPanelVersions, checkAndResetVersion);

const handleLoad = () => {
  if (!props.tunnel) return;
  loading.value = true;
  send(ipcRouters.FRP_PANEL.getConfig, { tunnelId: props.tunnel.id });
};

/** 校验失败时切换到对应 Tab，避免其他页签里的错误不可见 */
const revealInvalidField = async (fields?: Record<string, unknown>) => {
  const invalidField = formRef.value?.fields.find(
    field => fields?.[field.propString]
  );
  if (!invalidField) return;
  const tab =
    invalidField.$el?.closest<HTMLElement>("[data-frpp-tab]")?.dataset.frppTab;
  if (tab) activeTab.value = tab;
  await nextTick();
  invalidField.$el?.scrollIntoView({ block: "center" });
  invalidField.$el
    ?.querySelector<HTMLElement>(
      'input:not([disabled]):not([type="hidden"]), textarea:not([disabled]), [tabindex="0"]'
    )
    ?.focus({ preventScroll: true });
};

const handleSubmit = useDebounceFn(() => {
  if (!formRef.value || !props.tunnel) return;
  formRef.value.validate(async (valid, fields) => {
    if (!valid) {
      await revealInvalidField(fields);
      return;
    }
    const data = _.cloneDeep(formData.value);
    data.tunnelId = props.tunnel!.id;
    data.clientId = data.clientId.trim();
    data.clientSecret = data.clientSecret.trim();
    data.rpcUrl = data.rpcUrl.trim();
    data.apiUrl = data.apiUrl.trim();
    if (binarySource.value === "custom") {
      data.customFrppPath = data.customFrppPath.trim();
      data.frppVersion = null;
    } else {
      data.customFrppPath = "";
    }
    saving.value = true;
    send(ipcRouters.FRP_PANEL.saveConfig, {
      ...data,
      name: data.instanceName.trim(),
      autoStart: data.autoStart
    });
  });
}, 300);

const handleKeydown = (e: KeyboardEvent) => {
  if (!drawerVisible.value) return;
  if ((e.ctrlKey || e.metaKey) && (e.key === "s" || e.key === "S")) {
    e.preventDefault();
    handleSubmit();
  }
};

const handleBeforeClose = (done: () => void) => {
  if (!formDirty.value) {
    done();
    return;
  }
  ElMessageBox.confirm(
    t("tunnel.closeDirty.message"),
    t("tunnel.closeDirty.title"),
    {
      type: "warning",
      confirmButtonText: t("tunnel.closeDirty.confirm"),
      cancelButtonText: t("tunnel.closeDirty.cancel")
    }
  )
    .then(() => done())
    .catch(() => {});
};

const handleGoToDownload = () => {
  handleBeforeClose(() => {
    drawerVisible.value = false;
    router.push({ name: "Download", query: { provider: "frp-panel" } });
  });
};

const handleBrowse = () => {
  send(ipcRouters.SYSTEM.selectLocalFile, { name: "", extensions: [] });
};

watch(
  () => [drawerVisible.value, props.tunnel?.id],
  ([open]) => {
    hydratingForm = true;
    formDirty.value = false;
    formRef.value?.clearValidate();
    if (open) {
      activeTab.value = "instance";
      formData.value = defaultFormData(props.tunnel?.id);
      formData.value.instanceName =
        tunnelName.value || props.tunnel?.name || "";
      formData.value.autoStart = props.tunnel?.autoStart ?? false;
      binarySource.value = "downloaded";
      frpcDesktopStore.refreshDownloadedVersion();
      handleLoad();
    }
  }
);

onMounted(() => {
  listenerCleanups.push(
    on(
      ipcRouters.FRP_PANEL.getConfig,
      (data: FrpPanelSettings) => {
        if (!drawerVisible.value || data?.tunnelId !== props.tunnel?.id) {
          return;
        }
        hydratingForm = true;
        const { instanceName, autoStart } = formData.value;
        formData.value = {
          ...defaultFormData(data.tunnelId),
          ...data,
          instanceName,
          autoStart
        };
        checkAndResetVersion();
        binarySource.value = formData.value.customFrppPath?.trim()
          ? "custom"
          : "downloaded";
        loading.value = false;
        formDirty.value = false;
        nextTick(() => {
          hydratingForm = false;
        });
      },
      (_bizCode: string, message: string) => {
        loading.value = false;
        ElMessage({ type: "error", message });
      }
    )
  );

  listenerCleanups.push(
    on(
      ipcRouters.FRP_PANEL.saveConfig,
      () => {
        saving.value = false;
        formDirty.value = false;
        ElMessage({
          type: "success",
          message: t("tunnel.message.saveSuccess")
        });
        tunnelStore.refreshTunnels();
      },
      (_bizCode: string, message: string) => {
        saving.value = false;
        ElMessage({ type: "error", message });
      }
    )
  );

  listenerCleanups.push(
    on(ipcRouters.SYSTEM.selectLocalFile, data => {
      // frpc 配置抽屉、cloudflared 抽屉和代理页也会选择文件，只处理本抽屉打开时的选择
      if (!drawerVisible.value || data?.canceled) return;
      formData.value.customFrppPath = data.path as string;
    })
  );

  window.addEventListener("keydown", handleKeydown);
});

onUnmounted(() => {
  window.removeEventListener("keydown", handleKeydown);
  listenerCleanups.splice(0).forEach(off => off());
});
</script>

<template>
  <el-drawer
    v-model="drawerVisible"
    size="min(760px, 92%)"
    class="config-drawer"
    :before-close="handleBeforeClose"
  >
    <template #header="{ titleId, titleClass }">
      <h2 :id="titleId" :class="titleClass" :title="tunnelName">
        {{ t("tunnel.config.title", { name: tunnelName }) }}
      </h2>
    </template>
    <div v-loading="loading" class="pr-2">
      <el-form
        ref="formRef"
        :model="formData"
        :rules="rules"
        label-position="right"
        label-width="130"
      >
        <el-tabs v-model="activeTab" class="config-tabs">
          <el-tab-pane name="instance" data-frpp-tab="instance">
            <template #label>
              <span class="config-tab-label">
                <IconifyIconOffline class="text-base" icon="settings" />
                {{ t("tunnel.frpPanel.tab.instance") }}
              </span>
            </template>
            <TunnelSettings
              v-if="drawerVisible && tunnel"
              :key="tunnel.id"
              v-model:name="formData.instanceName"
              v-model:auto-start="formData.autoStart"
              :tunnel="tunnel"
            />
          </el-tab-pane>

          <el-tab-pane name="client" data-frpp-tab="client">
            <template #label>
              <span class="config-tab-label">
                <IconifyIconOffline class="text-base" icon="cloud" />
                {{ t("tunnel.frpPanel.tab.client") }}
              </span>
            </template>
            <div class="mb-4">
              <el-alert type="info" :closable="false" show-icon>
                <template #title>
                  <span class="leading-relaxed">{{
                    t("tunnel.frpPanel.intro")
                  }}</span>
                </template>
              </el-alert>
            </div>
            <el-form-item
              :label="t('tunnel.frpPanel.clientId.label')"
              prop="clientId"
            >
              <el-input
                v-model="formData.clientId"
                autocomplete="off"
                :placeholder="t('tunnel.frpPanel.clientId.placeholder')"
              />
            </el-form-item>
            <el-form-item
              :label="t('tunnel.frpPanel.clientSecret.label')"
              prop="clientSecret"
            >
              <el-input
                v-model="formData.clientSecret"
                type="password"
                show-password
                autocomplete="off"
                :placeholder="t('tunnel.frpPanel.clientSecret.placeholder')"
              />
            </el-form-item>
            <el-form-item
              :label="t('tunnel.frpPanel.rpcUrl.label')"
              prop="rpcUrl"
            >
              <el-input
                v-model="formData.rpcUrl"
                autocomplete="off"
                :placeholder="t('tunnel.frpPanel.rpcUrl.placeholder')"
              />
            </el-form-item>
            <el-form-item
              :label="t('tunnel.frpPanel.apiUrl.label')"
              prop="apiUrl"
            >
              <el-input
                v-model="formData.apiUrl"
                autocomplete="off"
                :placeholder="t('tunnel.frpPanel.apiUrl.placeholder')"
              />
            </el-form-item>
          </el-tab-pane>

          <el-tab-pane name="binary" data-frpp-tab="binary">
            <template #label>
              <span class="config-tab-label">
                <IconifyIconOffline class="text-base" icon="terminal-rounded" />
                {{ t("tunnel.frpPanel.tab.binary") }}
              </span>
            </template>
            <el-form-item :label="t('tunnel.frpPanel.source.label')">
              <el-radio-group v-model="binarySource">
                <el-radio-button value="downloaded">
                  {{ t("tunnel.frpPanel.source.downloaded") }}
                </el-radio-button>
                <el-radio-button value="custom">
                  {{ t("tunnel.frpPanel.source.custom") }}
                </el-radio-button>
              </el-radio-group>
            </el-form-item>
            <el-form-item
              v-if="binarySource === 'downloaded'"
              :label="t('tunnel.frpPanel.version.label')"
            >
              <el-select
                v-model="formData.frppVersion"
                class="w-full"
                clearable
                :placeholder="t('tunnel.frpPanel.version.placeholder')"
                :no-data-text="t('tunnel.frpPanel.version.empty')"
              >
                <el-option
                  v-for="v in frpcDesktopStore.downloadedFrpPanelVersions"
                  :key="v.githubReleaseId"
                  :label="v.name"
                  :value="v.githubReleaseId"
                />
              </el-select>
              <div
                class="flex flex-wrap gap-2 justify-between items-center mt-1 w-full"
              >
                <span class="text-xs text-text_color_secondary">
                  {{ t("tunnel.frpPanel.version.autoHint") }}
                </span>
                <span class="flex gap-2">
                  <el-link
                    type="primary"
                    @click="frpcDesktopStore.refreshDownloadedVersion()"
                  >
                    <IconifyIconOffline class="mr-1" icon="refresh-rounded" />
                    {{ t("config.button.manualRefresh") }}
                  </el-link>
                  <el-link type="primary" @click="handleGoToDownload">
                    <IconifyIconOffline class="mr-1" icon="download" />
                    {{ t("config.button.goToDownload") }}
                  </el-link>
                </span>
              </div>
            </el-form-item>
            <el-form-item
              v-else
              :label="t('tunnel.frpPanel.customPath.label')"
              prop="customFrppPath"
            >
              <div class="flex flex-wrap gap-2 items-center w-full">
                <el-input
                  v-model="formData.customFrppPath"
                  class="flex-1 min-w-[200px]"
                  clearable
                  :placeholder="t('tunnel.frpPanel.customPath.placeholder')"
                />
                <el-button @click="handleBrowse">
                  <IconifyIconOffline class="mr-1" icon="file-open-rounded" />
                  {{ t("config.button.browse") }}
                </el-button>
              </div>
            </el-form-item>
          </el-tab-pane>
        </el-tabs>
      </el-form>
    </div>
    <template #footer>
      <el-button @click="handleBeforeClose(() => (drawerVisible = false))">
        <IconifyIconOffline class="mr-2" icon="cancel-presentation" />
        {{ t("common.close") }}
      </el-button>
      <el-button
        type="primary"
        :loading="saving"
        :title="t('config.button.saveWithShortcut')"
        @click="handleSubmit"
      >
        <IconifyIconOffline class="mr-2" icon="save-rounded" />
        {{ t("common.save") }}
      </el-button>
    </template>
  </el-drawer>
</template>
