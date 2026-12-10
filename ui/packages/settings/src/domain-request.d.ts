export declare function createDomainRequest(
  command: string,
  payload: Record<string, unknown>,
  requestId: string
): {
  protocol_version: 1;
  request_id: string;
  command: string;
  payload: Record<string, unknown>;
  character_id?: string;
};
