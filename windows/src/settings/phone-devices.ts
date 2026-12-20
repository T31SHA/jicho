import type { PhoneLinkDevice } from "../core/bridge";

export function needsPairingUpgrade(devices: readonly Pick<PhoneLinkDevice, "secure">[], connectedClients: number): boolean {
  return devices.some((device) => !device.secure) || (devices.length === 0 && connectedClients > 0);
}

export function isLegacyDevice(device: Pick<PhoneLinkDevice, "secure">): boolean {
  return !device.secure;
}

export function countLegacyDevices(devices: readonly Pick<PhoneLinkDevice, "secure">[]): number {
  return devices.filter(isLegacyDevice).length;
}
