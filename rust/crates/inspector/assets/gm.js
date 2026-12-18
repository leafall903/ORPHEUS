"use strict";

const publishButton = document.querySelector("#publish");
const publicationStatus = document.querySelector("#publication-status");
const eventsUrl = "/api/gm/v1/events";

function showStatus(message, state) {
  publicationStatus.textContent = message;
  publicationStatus.dataset.state = state;
}

async function updatePublication(publish = false) {
  publishButton.disabled = true;
  if (publish) showStatus("正在发布…", "pending");

  try {
    const response = await fetch(eventsUrl, publish ? {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ event: "archives" })
    } : undefined);
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    const publication = await response.json();
    const published = publication.events.includes("archives");
    showStatus(published ? "已发布到全服" : "尚未发布", published ? "live" : "pending");
    publishButton.disabled = published;
  } catch {
    showStatus(publish ? "无法确认发布结果，可重试。" : "无法读取发布状态。", "stale");
    publishButton.disabled = false;
  }
}

publishButton.addEventListener("click", () => updatePublication(true));
updatePublication();
