//! Installing the liquid feature in one call.

use viewport_lib::plugin_api::{ItemTypeId, PluginInstallCtx, PluginInstaller};
use viewport_lib::{ViewportError, ViewportResult};

use super::plugin::LiquidPlugin;

/// The liquid feature, for
/// [`install_plugin`](viewport_lib::install_plugin) or
/// [`ViewportInstance::install_plugin`](viewport_lib::runners::ViewportInstance::install_plugin).
pub struct Liquid;

/// What installing [`Liquid`] registered, for uninstalling it later.
pub struct LiquidHandle {
    item_type: ItemTypeId,
}

impl PluginInstaller for Liquid {
    type Handle = LiquidHandle;

    fn install(self, ctx: &mut PluginInstallCtx<'_>) -> ViewportResult<LiquidHandle> {
        let item_type = ctx
            .renderer
            .with_item_type_plugin(ctx.device, Box::new(LiquidPlugin::default()))?;
        Ok(LiquidHandle { item_type })
    }

    fn uninstall(handle: LiquidHandle, ctx: &mut PluginInstallCtx<'_>) -> ViewportResult<()> {
        ctx.renderer
            .remove_item_type_plugin(handle.item_type)
            .map(|_| ())
            .ok_or(ViewportError::PluginUninstallUnsupported { feature: "liquid" })
    }

    fn reattach_renderer(
        handle: &mut LiquidHandle,
        ctx: &mut PluginInstallCtx<'_>,
    ) -> ViewportResult<()> {
        handle.item_type = ctx
            .renderer
            .with_item_type_plugin(ctx.device, Box::new(LiquidPlugin::default()))?;
        Ok(())
    }
}
