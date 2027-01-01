//! Report writers for `cargo xtask fuzz-spatial`.

use std::fs;
use std::path::Path;

use super::miner::{HazardCategory, MinedMap};
use super::oracles::AlarmCluster;
use super::runner::FuzzStats;

pub fn write_reports(
    out_dir: &Path,
    mined_maps: &[MinedMap],
    clusters: &[AlarmCluster],
    total_stats: &FuzzStats,
) -> Result<(), String> {
    fs::create_dir_all(out_dir).map_err(|e| format!("create {}: {e}", out_dir.display()))?;

    let json_path = out_dir.join("fuzz_spatial_clusters.json");
    let json =
        serde_json::to_string_pretty(clusters).map_err(|e| format!("serialize clusters: {e}"))?;
    fs::write(&json_path, json).map_err(|e| format!("write {}: {e}", json_path.display()))?;

    let mut md = String::new();
    md.push_str("# ORPHEUS T3a 全 32 英雄自动空间排雷报告\n\n");
    md.push_str(&format!(
        "- 地图数：`{}`\n- 英雄数：`{}`\n- 总执行序列：`{}`\n- 总仿真 tick：`{}`\n- 聚类总数：`{}`\n- 总耗时：`{:.2}s`\n\n",
        total_stats.maps_run,
        total_stats.heroes_run,
        total_stats.total_runs,
        total_stats.total_ticks,
        clusters.len(),
        total_stats.elapsed_secs
    ));

    md.push_str("## 1. 地图高危锚点挖掘统计\n\n");
    md.push_str("| 地图 GUID | 采样数 | 不可破坏栏杆 | 可破坏栏杆 | 悬崖 | 陡坡 | 低顶棚 | 墙角门框 | 高低台 | 平台/跳板 | 总锚点 |\n");
    md.push_str("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n");
    for m in mined_maps {
        let c = |cat: HazardCategory| m.counts.get(&cat).copied().unwrap_or(0);
        md.push_str(&format!(
            "| `{}` | {} | {} | {} | {} | {} | {} | {} | {} | {} | **{}** |\n",
            m.spec.tag,
            m.samples_scanned,
            c(HazardCategory::UnbreakableRailing),
            c(HazardCategory::BreakableRailing),
            c(HazardCategory::CliffEdge),
            c(HazardCategory::SteepSlope),
            c(HazardCategory::LowCeiling),
            c(HazardCategory::CornerDoorway),
            c(HazardCategory::HighLowEdge),
            c(HazardCategory::PlatformJumpPad),
            m.anchors.len(),
        ));
    }

    md.push_str("\n## 2. 按根因归类的排雷优先级榜单\n\n");
    if clusters.is_empty() {
        md.push_str("本次排雷未触发任何报警器。\n");
    } else {
        md.push_str("| 排名 | 报警类型 | 根因桶 | 涉及英雄数 | 命中次数 | 地图 | 地形类别 | 最小种子位置 |\n");
        md.push_str("| ---: | --- | --- | ---: | ---: | --- | --- | --- |\n");
        for (i, cl) in clusters.iter().enumerate().take(40) {
            let cats: Vec<String> = cl.categories.iter().map(|c| format!("{c:?}")).collect();
            let p = cl.minimal_seed.start_position;
            md.push_str(&format!(
                "| #{} | `{}` | `{}` | {} | {} | {} | {} | `[{:.1}, {:.1}, {:.1}]` |\n",
                i + 1,
                cl.alarm.code(),
                cl.root_cause.replace('|', "/"),
                cl.unique_heroes.len(),
                cl.total_hits,
                cl.unique_maps.len(),
                cats.join(", "),
                p[0],
                p[1],
                p[2]
            ));
        }
    }

    let md_path = out_dir.join("fuzz_spatial_report.md");
    fs::write(&md_path, md).map_err(|e| format!("write {}: {e}", md_path.display()))?;
    println!("Wrote {}", md_path.display());
    println!("Wrote {}", json_path.display());
    Ok(())
}
