/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * This browser as a video contributor: its camera and microphone to the Tap (and on to MediaMTX) with WHIP
 * (WebRTC-HTTP Ingestion Protocol).
 *
 * Why: XTM.WBSps.ca#276, "a browser sends picture and sound". The video must be H.264: the way from MediaMTX to
 * mxl-srt-gateway does not carry VP8.
 */

let sending: { connection: RTCPeerConnection; stream: MediaStream } | null = null;

/** Ends the camera and microphone of this browser. */
export function stopCamera(): void {
  sending?.connection.close();
  sending?.stream.getTracks().forEach((track) => track.stop());
  sending = null;
}

/** Tells if this browser sends now. */
export const cameraOn = (): boolean => sending !== null;

/** Sends camera and microphone as the contributor `peer` to the Tap at `base`. An error says why not. */
export async function sendCamera(peer: string, base: string): Promise<void> {
  stopCamera();
  const stream = await navigator.mediaDevices.getUserMedia({ audio: true, video: { width: 1280, height: 720, frameRate: 30 } });
  const connection = new RTCPeerConnection();
  sending = { connection, stream };
  try {
    connection.addTransceiver(stream.getAudioTracks()[0]!, { direction: 'sendonly' });
    const video = connection.addTransceiver(stream.getVideoTracks()[0]!, { direction: 'sendonly' });
    video.setCodecPreferences(RTCRtpSender.getCapabilities('video')!.codecs.filter((codec) => codec.mimeType === 'video/H264'));
    await connection.setLocalDescription(await connection.createOffer());
    // MediaMTX takes the whole offer at once: wait for the addresses, at most 2 seconds
    await new Promise<void>((done) => {
      const timer = window.setTimeout(done, 2000);
      connection.addEventListener('icegatheringstatechange', () => { if (connection.iceGatheringState === 'complete') { clearTimeout(timer); done(); } });
    });
    const reply = await fetch(`${base}/api/webrtc/video/whip/${peer}`, { method: 'POST', headers: { 'Content-Type': 'application/sdp' }, body: connection.localDescription!.sdp });
    if (reply.status !== 201) throw new Error(String((await reply.json().catch(() => null))?.error ?? `HTTP ${reply.status}`));
    await connection.setRemoteDescription({ type: 'answer', sdp: await reply.text() });
  } catch (error) {
    stopCamera();
    throw error;
  }
}
