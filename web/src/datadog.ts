import { datadogRum } from '@datadog/browser-rum';
import { datadogLogs } from '@datadog/browser-logs';

export async function initDatadog() {
  try {
    const res = await fetch('/api/dd-config');
    if (!res.ok) return;
    const cfg = await res.json();
    if (cfg.enabled === false || !cfg.clientToken) return;

    // RUM (includes browser APM traces)
    if (cfg.applicationId) {
      datadogRum.init({
        applicationId: cfg.applicationId,
        clientToken: cfg.clientToken,
        site: cfg.site || 'datadoghq.com',
        service: cfg.service || 'game-designer',
        env: cfg.env || 'dev',
        version: '0.1.0',
        sessionSampleRate: 100,
        sessionReplaySampleRate: 100,
        trackUserInteractions: true,
        trackResources: true,
        trackLongTasks: true,
        defaultPrivacyLevel: 'allow',
        allowedTracingUrls: [window.location.origin],
      });
    }

    // Browser Logs
    datadogLogs.init({
      clientToken: cfg.clientToken,
      site: cfg.site || 'datadoghq.com',
      service: cfg.service || 'game-designer',
      env: cfg.env || 'dev',
      forwardErrorsToLogs: true,
      sessionSampleRate: 100,
    });

    console.log('[dd] Datadog initialized');
  } catch (e) {
    console.warn('[dd] Datadog init failed:', e);
  }
}
