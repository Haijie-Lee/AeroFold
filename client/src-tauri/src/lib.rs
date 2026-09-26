pub mod identity;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

// T0（plan §5-T0 步骤 3，R-4）：最小测试钉住「src-tauri 独立 workspace 内 cargo test 可行」这一可行性本身
#[cfg(test)]
mod smoke {
    #[test]
    fn t0_cargo_test_runs() {
        assert_eq!(1 + 1, 2);
    }
}
