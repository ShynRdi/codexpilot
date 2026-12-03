export type NativeReasoningEffortOption = {
  reasoningEffort: string;
  description: string;
};

export type NativeModel = {
  id: string;
  model: string;
  displayName: string;
  description: string;
  defaultReasoningEffort: string;
  supportedReasoningEfforts: NativeReasoningEffortOption[];
  isDefault: boolean;
};

function stringValue(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

function objectValue(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : null;
}

export function normalizeReasoningEffort(value: unknown): NativeReasoningEffortOption | null {
  const item = objectValue(value);
  const reasoningEffort = stringValue(item?.reasoningEffort);
  if (!reasoningEffort) return null;
  return { reasoningEffort, description: stringValue(item?.description) };
}

export function normalizeModelCatalog(payload: unknown): NativeModel[] {
  const root = objectValue(payload);
  const values = Array.isArray(root?.data) ? root.data : [];
  return values.flatMap((value) => {
    const item = objectValue(value);
    const id = stringValue(item?.id);
    const model = stringValue(item?.model);
    if (!id || !model) return [];
    const efforts = Array.isArray(item?.supportedReasoningEfforts)
      ? item.supportedReasoningEfforts.flatMap((effort) => {
        const normalized = normalizeReasoningEffort(effort);
        return normalized ? [normalized] : [];
      })
      : [];
    const defaultReasoningEffort = stringValue(item?.defaultReasoningEffort);
    return [{
      id,
      model,
      displayName: stringValue(item?.displayName) || model,
      description: stringValue(item?.description),
      defaultReasoningEffort,
      supportedReasoningEfforts: efforts,
      isDefault: item?.isDefault === true,
    }];
  });
}

export function modelForSelection(models: NativeModel[], value: string): NativeModel | undefined {
  return models.find((model) => model.model === value || model.id === value);
}

export function defaultModel(models: NativeModel[], currentValue: string): NativeModel | undefined {
  return modelForSelection(models, currentValue) || models.find((model) => model.isDefault) || models[0];
}

export function effortIsSupported(model: NativeModel | undefined, value: string): boolean {
  return Boolean(model && model.supportedReasoningEfforts.some((effort) => effort.reasoningEffort === value));
}

export function readableEffortLabel(value: string): string {
  return value.replace(/[-_]+/g, " ").replace(/\b\w/g, (letter) => letter.toUpperCase());
}
