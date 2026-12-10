export type ApiErrorDetails = {
  status: number;
  code?: string;
  message: string;
  retryable: boolean;
};

export class ApiError extends Error {
  readonly status: number;
  readonly code?: string;
  readonly retryable: boolean;

  constructor(details: ApiErrorDetails) {
    super(details.message);
    this.name = "ApiError";
    this.status = details.status;
    this.code = details.code;
    this.retryable = details.retryable;
  }
}

function record(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : {};
}

export function decodeApiError(status: number, payload: unknown): ApiError {
  const body = record(payload);
  const error = record(body.error);
  const message = typeof error.message === "string"
    ? error.message
    : typeof body.error === "string"
      ? body.error
      : typeof body.message === "string"
        ? body.message
        : `Request failed (${status})`;
  return new ApiError({
    status,
    code: typeof error.code === "string" ? error.code : undefined,
    message,
    retryable: error.retryable === true,
  });
}

export function notifyAuthenticationLoss(status: number): void {
  if (status === 401 && typeof window !== "undefined") {
    window.dispatchEvent(new CustomEvent("codexpilot:authentication-lost"));
  }
}

export function errorMessage(error: unknown, fallback: string): string {
  return error instanceof ApiError || error instanceof Error ? error.message : fallback;
}

export function isOptionalProviderUnavailable(error: unknown): boolean {
  return error instanceof ApiError && error.code === "AGENT_UNAVAILABLE";
}
